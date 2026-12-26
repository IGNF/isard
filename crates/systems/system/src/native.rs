//! The native ports: HTTPS on the calling thread (`ureq`: rustls, gzip, the proxy of `https_proxy`) with an HTTP cache
//! as a browser has (`Network`; `cache_rules`: what is kept and for how long; `cache`: where, on disk or in memory),
//! the thread's own sleep (`Thread`), and `block_on` to wait
//! for a future on a thread; `local`: the tasks, the clock and the network of a thread that never waits (the
//! application's); `console`: the standard error; `threads`: the `Tasks` port on native threads; `images`: the `ImageDecode` port on native
//! threads; `video`: the `VideoDecode` port on the operating system's decoder. A request is made when its future is first polled, to its end: call it from a thread of its own, never the
//! window's.

pub mod cache;
mod cache_rules;
pub mod console;
pub mod images;
pub mod local;
pub mod threads;
pub mod video;

use crate::fnv1a;
use crate::ports::cache::Cache;
use crate::ports::clock::Clock;
use crate::ports::fetch::{Answer, Fetch, FetchError, Request, Timeout, has_body};
use cache::{DiskCache, MemoryCache};
use cache_rules::{Freshness, Record};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::http::HeaderMap;

/// The largest body read (a tile is some kilobytes, a style or a TileJSON less)
const BODY_LIMIT: u64 = 32 << 20;
/// A request with no answer by then is a network error (a request's own `Timeout` set aside)
const TIMEOUT: Duration = Duration::from_secs(30);
/// Connections kept open per server: as many as the application's threads asking at once
const IDLE_CONNECTIONS: usize = 24;
/// The disk cache's budget unless the application chooses another: about 40,000 raster tiles of 25 kB, which its own
/// thread lists in 80 ms, at the start and each time a tenth of the budget was written
const DISK_CACHE_MB: u64 = 1024;
/// The memory cache's budget, for an application that gives no folder: about 2,500 raster tiles of 25 kB
const MEMORY_CACHE_MB: usize = 64;
/// Threads asking again for the stale answers already given: few, so that they leave the connections to the tiles
/// the map waits for
const REVALIDATION_THREADS: usize = 4;

/// The client: its connections and its cache
#[derive(Clone)]
pub struct Network {
    agent: ureq::Agent,
    /// Says which application asks: the servers' answers may vary with it
    user_agent: Arc<str>,
    /// None: every request goes to the network
    cache: Option<Arc<dyn Cache>>,
    /// The version (`Record::version`) of the files read by ranges, as their servers last named it, by the hash of
    /// their URL: a range kept from another version is not mixed with the new ones
    file_versions: Arc<Mutex<HashMap<u64, String>>>,
    revalidations: Arc<Mutex<Revalidations>>,
}

/// The stale answers given that are to be asked again, and the threads asking
#[derive(Default)]
struct Revalidations {
    waiting: VecDeque<(String, Option<Range<u64>>)>,
    /// The keys of those waiting or being asked: an answer given many times is asked again once
    keys: HashSet<String>,
    threads: usize,
}

/// What is asked: a URL, or a range of its bytes
#[derive(Clone, Copy)]
struct Get<'a> {
    url: &'a str,
    range: Option<&'a Range<u64>>,
}

impl Get<'_> {
    /// Its key in the cache: a range is kept apart from the file and from the file's other ranges
    fn key(&self) -> Cow<'_, str> {
        match self.range {
            Some(range) => Cow::Owned(format!("{}#bytes={}-{}", self.url, range.start, range.end)),
            None => Cow::Borrowed(self.url),
        }
    }

    /// The status of the answer to keep, and to give back from the cache: a server that ignores ranges answers one
    /// with 200 and the whole file, which is not kept
    fn kept_status(&self) -> u16 {
        if self.range.is_some() { 206 } else { 200 }
    }
}

/// An answer found in the cache
struct Kept {
    body: Vec<u8>,
    record: Record,
}

impl Network {
    /// A client keeping its answers in the folder `cache_folder`, or in memory without one, its requests saying
    /// `user_agent` (the application's name and version)
    #[must_use]
    pub fn new(user_agent: &str, cache_folder: Option<PathBuf>) -> Self {
        let cache: Arc<dyn Cache> = match cache_folder {
            Some(folder) => Arc::new(DiskCache::new(folder, DISK_CACHE_MB << 20)),
            None => Arc::new(MemoryCache::new(MEMORY_CACHE_MB << 20)),
        };

        Self::with_cache(user_agent, Some(cache))
    }

    /// A client keeping its answers in the application's own `cache`, or a `DiskCache` with its own budget; None:
    /// every request goes to the network
    #[must_use]
    pub fn with_cache(user_agent: &str, cache: Option<Arc<dyn Cache>>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .max_idle_connections_per_host(IDLE_CONNECTIONS)
            .user_agent(user_agent)
            .build()
            .new_agent();

        Self {
            agent,
            user_agent: user_agent.into(),
            cache,
            file_versions: Arc::default(),
            revalidations: Arc::default(),
        }
    }

    /// The answer to a GET of `url`, on this thread; `range`: those bytes only (a range request, 206 when the server
    /// takes it); `reload`: past the cache. None for no answer
    #[must_use]
    pub fn answer(&self, url: &str, range: Option<&Range<u64>>, reload: bool) -> Option<Answer> {
        self.get(url, range, reload, None).ok()
    }

    /// The answer from the cache when it may be given, else from the server
    fn get(
        &self,
        url: &str,
        range: Option<&Range<u64>>,
        reload: bool,
        timeout: Option<Timeout>,
    ) -> Result<Answer, ureq::Error> {
        let get = Get { url, range };
        let kept = if reload { None } else { self.kept(get) };

        if let Some(kept) = kept {
            match kept.record.freshness(unix_seconds()) {
                Freshness::Fresh => Ok(Answer::new(get.kept_status(), kept.body)),
                Freshness::StaleWhileRevalidate => {
                    self.revalidate_later(get);

                    Ok(Answer::new(get.kept_status(), kept.body))
                }
                Freshness::Expired => self.revalidate(get, kept, timeout),
            }
        } else {
            self.ask(get, None, timeout)
        }
    }

    /// The answer the cache holds, whether or not it may still be given
    fn kept(&self, get: Get<'_>) -> Option<Kept> {
        let mut body = self.cache.as_ref()?.read(&get.key())?;
        let mut record = Record::take_from(&mut body)?;

        // Given to another version of the application, and the server says it may differ
        if record
            .user_agent
            .as_deref()
            .is_some_and(|given_to| given_to != &*self.user_agent)
        {
            return None;
        }

        if get.range.is_some() && self.is_of_another_version(get.url, &record) {
            record.lifetime_secs = 0;
            record.stale_secs = 0;
            record.must_revalidate = true;
        }

        Some(Kept { body, record })
    }

    /// Whether the server has since named another version of the file at `url` than the one of `record`
    fn is_of_another_version(&self, url: &str, record: &Record) -> bool {
        locked(&self.file_versions)
            .get(&fnv1a(url.as_bytes()))
            .is_some_and(|version| record.version() != Some(version))
    }

    /// Asks the server whether `kept` still stands. When the server does not answer, or fails (5xx), `kept` is given
    /// even so, unless its server forbids it (RFC 9111, 4.2.4 and 4.3.3): a map seen before is drawn offline
    fn revalidate(&self, get: Get<'_>, kept: Kept, timeout: Option<Timeout>) -> Result<Answer, ureq::Error> {
        let answer = self.ask(get, Some(&kept), timeout);
        let failed = answer.as_ref().map_or(true, |answer| answer.status >= 500);

        if failed && !kept.record.must_revalidate {
            return Ok(Answer::new(get.kept_status(), kept.body));
        }

        answer
    }

    /// Has a thread ask again for an answer given stale, unless one already does. The thread ends when none is left
    fn revalidate_later(&self, get: Get<'_>) {
        let mut revalidations = locked(&self.revalidations);

        if !revalidations.keys.insert(get.key().into_owned()) {
            return;
        }

        revalidations
            .waiting
            .push_back((get.url.to_owned(), get.range.cloned()));

        if revalidations.threads == REVALIDATION_THREADS {
            return;
        }

        revalidations.threads += 1;
        drop(revalidations);

        let network = self.clone();
        let started = std::thread::Builder::new()
            .name("isard revalidation".to_owned())
            .spawn(move || network.revalidate_waiting());

        if let Err(error) = started {
            locked(&self.revalidations).threads -= 1;
            console::warn(&format!("isard: no thread to ask again for stale answers: {error}"));
        }
    }

    /// Asks again for the stale answers given, until none waits
    fn revalidate_waiting(&self) {
        loop {
            let mut revalidations = locked(&self.revalidations);
            let Some((url, range)) = revalidations.waiting.pop_front() else {
                revalidations.threads -= 1;

                return;
            };

            drop(revalidations);

            let get = Get {
                url: &url,
                range: range.as_ref(),
            };

            if let Some(kept) = self.kept(get) {
                // A failure leaves the entry as it is; once expired, it is asked again by whoever wants it, who gets
                // the error
                drop(self.ask(get, Some(&kept), None));
            }

            locked(&self.revalidations).keys.remove(&*get.key());
        }
    }

    /// Asks the server, and keeps its answer when it may be; `kept`: what the cache holds, which the server may
    /// confirm (304) rather than send again
    fn ask(&self, get: Get<'_>, kept: Option<&Kept>, timeout: Option<Timeout>) -> Result<Answer, ureq::Error> {
        let asked_at = unix_seconds();
        let mut response = self.request(get, kept, timeout).call()?;
        let status = response.status().as_u16();
        let body = response.body_mut().with_config().limit(BODY_LIMIT).read_to_vec()?;
        let headers = response.headers();

        if status == 304
            && let Some(kept) = kept
        {
            self.keep(get, headers, asked_at, &kept.body, Some(&kept.record));

            return Ok(Answer::new(get.kept_status(), kept.body.clone()));
        }

        if status == get.kept_status() {
            self.keep(get, headers, asked_at, &body, None);
        } else if matches!(status, 404 | 410)
            && let Some(cache) = &self.cache
        {
            // No longer there: neither is what was kept of it
            cache.remove(&get.key());
        }

        let retry_after = headers
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse().ok());

        Ok(Answer {
            status,
            body,
            retry_after,
        })
    }

    /// The request of `get`, which the server may answer with 304 when it is about `kept`
    fn request(
        &self,
        get: Get<'_>,
        kept: Option<&Kept>,
        timeout: Option<Timeout>,
    ) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
        let mut request = self.agent.get(get.url);

        if let Some(range) = get.range {
            let last = range.end.saturating_sub(1);

            request = request.header("Range", format!("bytes={}-{last}", range.start));
        }
        if let Some(etag) = kept.and_then(|kept| kept.record.etag.as_ref()) {
            request = request.header("If-None-Match", etag);
        }
        if let Some(last_modified) = kept.and_then(|kept| kept.record.last_modified.as_ref()) {
            request = request.header("If-Modified-Since", last_modified);
        }

        // Each step until the answer's head within `answer`, as a hung server is given up in the browser; the whole
        // body within `body`
        match timeout {
            Some(Timeout { answer, body }) => request
                .config()
                .timeout_resolve(Some(answer))
                .timeout_connect(Some(answer))
                .timeout_send_request(Some(answer))
                .timeout_recv_response(Some(answer))
                .timeout_global(Some(body))
                .build(),
            None => request,
        }
    }

    /// Keeps an answer just received, or renews the one it confirms, when its headers allow it; else lets go of what
    /// the cache held in its place
    fn keep(&self, get: Get<'_>, headers: &HeaderMap, asked_at: u64, body: &[u8], confirmed: Option<&Record>) {
        let Some(cache) = &self.cache else { return };
        let Some(record) = Record::new(headers, &self.user_agent, asked_at, unix_seconds(), confirmed) else {
            cache.remove(&get.key());

            return;
        };

        if get.range.is_some()
            && let Some(version) = record.version()
        {
            locked(&self.file_versions).insert(fnv1a(get.url.as_bytes()), version.to_owned());
        }

        let mut entry = Vec::with_capacity(body.len() + 256);

        entry.extend_from_slice(body);
        record.append_to(&mut entry);
        cache.write(&get.key(), &entry);
    }

    /// The body of a GET of `request.url` on this thread, as `Fetch` gives it
    ///
    /// # Errors
    ///
    /// An error status, no answer, past `request.timeout`
    pub fn get_blocking(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        let answer = self
            .get(&request.url, request.range.as_ref(), request.reload, request.timeout)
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

/// What `mutex` holds, never locked while a file is read or a server asked. A thread that panicked with it left it
/// whole: each change under a lock is one insertion or removal
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The time in seconds since 1970, on this machine's clock: the dates of HTTP
fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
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
