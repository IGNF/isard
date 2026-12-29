//! The native ports: HTTPS on the calling thread (`ureq`: rustls, gzip, the proxy of `https_proxy`) with a cache on
//! disk standing for the browser's HTTP cache (`Network`: an answer is kept for ever, whatever its `Cache-Control`
//! says, `reload` alone replacing it), the thread's own sleep (`Thread`), and `block_on` to wait
//! for a future on a thread. A request is made when its future is first polled, to its end: call it from a thread of
//! its own, never the window's.
//!
//! - `local`: the tasks, the clock and the network of a thread that never waits (the application's)
//! - `console`: the standard error
//! - `threads`: the `Tasks` port on native threads
//! - `images`: the `ImageDecode` port on native threads
//! - `video`: the `VideoDecode` port on the operating system's decoder

pub mod console;
pub mod images;
pub mod local;
pub mod threads;
pub mod video;

use crate::fnv1a;
use crate::ports::clock::Clock;
use crate::ports::fetch::{Answer, Fetch, FetchError, Request, Timeout, has_body};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

/// A server silent this long, before its answer or in the middle of a body, is a network error (a request's own
/// `Timeout` set aside). A body may take longer as long as it comes: a video, a city model on a slow line
const SILENCE: Duration = Duration::from_secs(30);
/// Connections kept open per server: as many as the application's threads asking at once
const IDLE_CONNECTIONS: usize = 24;

/// The client: its connections and its cache on disk
#[derive(Clone)]
pub struct Network {
    agent: ureq::Agent,
    cache: Option<PathBuf>,
}

impl Network {
    /// A client keeping its answers in the folder `cache` (none: every request goes to the network), its requests
    /// saying `user_agent` (the application's name and version)
    #[must_use]
    pub fn new(user_agent: &str, cache: Option<PathBuf>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_resolve(Some(SILENCE))
            .timeout_connect(Some(SILENCE))
            .timeout_send_request(Some(SILENCE))
            .timeout_recv_response(Some(SILENCE))
            .timeout_per_read(Some(SILENCE))
            .http_status_as_error(false)
            .max_idle_connections_per_host(IDLE_CONNECTIONS)
            .user_agent(user_agent)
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
        timeout: Option<Timeout>,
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
            return Ok(Answer::new(kept, body));
        }

        let request = self.agent.get(url);
        let request = match range {
            Some(range) => request.header(
                "Range",
                format!("bytes={}-{}", range.start, range.end.saturating_sub(1).max(range.start)),
            ),
            None => request,
        };
        // Each step until the answer's head within `answer`, as a hung server is given up in the browser; the whole
        // body within `body`
        let request = match timeout {
            Some(Timeout { answer, body }) => request
                .config()
                .timeout_resolve(Some(answer))
                .timeout_connect(Some(answer))
                .timeout_send_request(Some(answer))
                .timeout_recv_response(Some(answer))
                .timeout_global(Some(body))
                .build(),
            None => request,
        };
        let mut response = request.call()?;
        let status = response.status().as_u16();
        // Whole seconds; the other form RFC 9110 allows, a date, is not read
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u32>().ok())
            .map(f64::from);
        // Whole whatever its size, as the browser's `fetch`: it grows as it comes, not from the length announced
        let body = response.body_mut().with_config().limit(u64::MAX).read_to_vec()?;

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

    /// The body of a GET of `request.url` on this thread, as `Fetch` gives it
    ///
    /// # Errors
    ///
    /// An error status, no answer, past `request.timeout`
    pub fn get_blocking(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        let answer = self
            .get(&request.url, request.range.as_ref(), false, request.timeout)
            .map_err(|error| match error {
                ureq::Error::Timeout(_) => FetchError::TimedOut,
                error => FetchError::Network(error.to_string()),
            })?;

        Ok(has_body(answer.status)?.then_some(answer.body))
    }
}

impl Fetch for Network {
    type Body = Vec<u8>;

    #[expect(
        clippy::unused_async_trait_impl,
        reason = "a native request blocks the thread that polls it, made when first polled"
    )]
    async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        self.get_blocking(request)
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
    fn now(&self) -> f64 {
        now()
    }

    async fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

/// Milliseconds since the process first asked the time, on the monotonic clock
fn now() -> f64 {
    /// The first time asked
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);

    START.elapsed().as_secs_f64() * 1000.0
}

/// What `work` answered, or an error saying why it panicked (a file its decoder trips on): the thread goes on, and what
/// waits for the answer has one
fn caught<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    // What the work was changing is dropped with it: only its answer leaves
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|panic| {
        let why = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("no message");

        Err(format!("panicked: {why}"))
    })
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
