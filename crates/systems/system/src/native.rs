//! The native ports: HTTPS on the calling thread (`ureq`: rustls, gzip, the proxy of `https_proxy`) with a cache on
//! disk standing for the browser's HTTP cache (`Network`), the thread's own sleep (`Thread`), and `block_on` to wait
//! for a future on a thread. A request is made when its future is first polled, to its end: call it from a thread of
//! its own, never the window's.

use crate::ports::clock::Clock;
use crate::ports::fetch::{Fetch, FetchError, Request, has_body};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

/// The largest body read (a tile is some kilobytes, a style or a TileJSON less)
const BODY_LIMIT: u64 = 32 << 20;
/// A request with no answer by then is a network error (a request's own `Timeout` set aside)
const TIMEOUT: Duration = Duration::from_secs(30);
/// Connections kept open per server: as many as the application's threads asking at once
const IDLE_CONNECTIONS: usize = 24;

/// An answer: its status, its body, and the seconds the server asks to wait before asking again (a 429's
/// `Retry-After`), when it says
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// Its HTTP status
    pub status: u16,
    /// Its body
    pub body: Vec<u8>,
    /// Seconds to wait before asking again (`Retry-After`), when the server says
    pub retry_after: Option<f64>,
}

/// The client: its connections and its cache on disk
#[derive(Clone)]
pub struct Network {
    agent: ureq::Agent,
    cache: Option<PathBuf>,
}

impl Network {
    /// A client keeping its answers in the folder `cache` (none: every request goes to the network)
    #[must_use]
    pub fn new(cache: Option<PathBuf>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .max_idle_connections_per_host(IDLE_CONNECTIONS)
            .user_agent(concat!("isard/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();

        if let Some(dir) = &cache {
            let _ = std::fs::create_dir_all(dir);
        }

        Self { agent, cache }
    }

    /// The answer to a GET of `url`, on this thread; `range`: those bytes only (a range request, 206 when the server
    /// takes it); `reload`: past the cache. None for no answer
    #[must_use]
    pub fn answer(&self, url: &str, range: Option<&Range<u64>>, reload: bool) -> Option<Answer> {
        self.get(url, range, reload, None).ok()
    }

    fn get(
        &self,
        url: &str,
        range: Option<&Range<u64>>,
        reload: bool,
        timeout: Option<crate::Timeout>,
    ) -> Result<Answer, ureq::Error> {
        // A range kept apart from the file and the file's other ranges
        let key = match range {
            Some(range) => format!("{url}#bytes={}-{}", range.start, range.end),
            None => url.to_owned(),
        };
        let cached = self
            .cache
            .as_ref()
            .map(|dir| dir.join(format!("{:016x}", fnv1a(key.as_bytes()))));
        // A range answered by the server (206) kept as it is, and given back as such
        let kept = if range.is_some() { 206 } else { 200 };

        if !reload && let Some(body) = cached.as_ref().and_then(|path| std::fs::read(path).ok()) {
            return Ok(Answer {
                status: kept,
                body,
                retry_after: None,
            });
        }

        let request = self.agent.get(url);
        let request = match range {
            Some(range) => request.header(
                "Range",
                format!("bytes={}-{}", range.start, range.end.saturating_sub(1)),
            ),
            None => request,
        };
        let request = match timeout {
            Some(timeout) => request
                .config()
                .timeout_recv_response(Some(timeout.answer))
                .timeout_global(Some(timeout.body))
                .build(),
            None => request,
        };
        let mut response = request.call()?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse().ok());
        let body = response.body_mut().with_config().limit(BODY_LIMIT).read_to_vec()?;

        // Only the answers that are there: a missing one or an error asked again next time, as a browser's cache does
        if status == kept
            && let Some(path) = &cached
        {
            let _ = std::fs::write(path, &body);
        }

        Ok(Answer {
            status,
            body,
            retry_after,
        })
    }
}

impl Fetch for Network {
    type Body = Vec<u8>;

    #[expect(
        clippy::unused_async_trait_impl,
        reason = "a native request blocks the thread that polls it, made when first polled"
    )]
    async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        let answer = self
            .get(&request.url, None, false, request.timeout)
            .map_err(|error| match error {
                ureq::Error::Timeout(_) => FetchError::TimedOut,
                error => FetchError::Network(error.to_string()),
            })?;

        Ok(has_body(answer.status)?.then_some(answer.body))
    }
}

/// The cache's folder for this user (the platform's caches: `~/Library/Caches` on Apple's systems, the app's own on
/// iOS, `$XDG_CACHE_HOME` or `~/.cache` on Linux, `%LOCALAPPDATA%` on Windows), `name` the application's
#[must_use]
pub fn cache_folder(name: &str) -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let base = if cfg!(target_vendor = "apple") {
        var("HOME").map(|home| home.join("Library/Caches"))
    } else if cfg!(windows) {
        var("LOCALAPPDATA")
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|home| home.join(".cache")))
    };

    base.map(|dir| dir.join(name))
}

/// The calling thread's time: a wait blocks it
#[derive(Clone, Copy, Debug, Default)]
pub struct Thread;

impl Clock for Thread {
    async fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

/// Runs a future to its end on this thread, the thread parked while it waits
pub fn block_on<F: Future>(future: F) -> F::Output {
    /// Wakes the parked thread
    struct Unpark(std::thread::Thread);

    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    let mut future = std::pin::pin!(future);
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut context = Context::from_waker(&waker);

    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        std::thread::park();
    }
}

/// FNV-1a, 64 bits: the name of a URL's file in the cache
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}
