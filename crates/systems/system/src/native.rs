//! The native ports: HTTPS on the calling thread (`ureq`: rustls, gzip, the proxy of `https_proxy`) with an HTTP cache
//! as a browser has (`Network`), the thread's own sleep (`Thread`), and `block_on` to wait for a future on a thread. A
//! request is made when its future is first polled, to its end: call it from a thread of its own, never the window's.
//!
//! - `cache_rules`: which answers are kept, and for how long
//! - `cache`: where they are, on disk or in memory
//! - `revalidations`: the stale answers given, asked again
//! - `local`: the tasks, the clock and the network of a thread that never waits (the application's)
//! - `console`: the standard error
//! - `threads`: the `Tasks` port on native threads
//! - `images`: the `ImageDecode` port on native threads
//! - `video`: the `VideoDecode` port on the operating system's decoder

pub mod cache;
mod cache_rules;
pub mod console;
pub mod images;
pub mod local;
mod revalidations;
pub mod threads;
pub mod video;

use crate::fnv1a;
use crate::ports::cache::Cache;
use crate::ports::clock::Clock;
use crate::ports::fetch::{Answer, Fetch, FetchError, Request, Timeout, has_body, range_header};
use crate::url::{origin, resolve};
use cache::{DiskCache, MemoryCache};
use cache_rules::{Freshness, Record, Redirects};
use revalidations::Revalidations;
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::http::HeaderMap;

/// A server silent this long, before its answer or in the middle of a body, is a network error (a request's own
/// `Timeout` set aside). A body may take longer as long as it comes: a video, a city model on a slow line
const SILENCE: Duration = Duration::from_secs(30);
/// While an expired answer is held that may be given instead: a second for the server to answer, five for the whole
/// body, as the map waits for it; a server that is only slower is asked again by a thread that has the time
const HELD_TIMEOUT: Timeout = Timeout {
    answer: Duration::from_secs(1),
    body: Duration::from_secs(5),
};
/// How long the answers held for a server that failed are given without asking it, unless its `Retry-After` says: a map
/// of a hundred expired tiles waits `HELD_TIMEOUT` for the first ones, not for each
const PAUSE: Duration = Duration::from_secs(10);
/// The longest `Retry-After` followed
const PAUSE_MAX: Duration = Duration::from_hours(1);
/// Redirects followed for one request, as many as `ureq` follows by itself
const REDIRECTS_MAX: usize = 10;
/// Connections kept open per server: as many as the application's threads asking at once
const IDLE_CONNECTIONS: usize = 24;
/// The disk cache's budget unless the application chooses another: about 40,000 raster tiles of 25 kB, which its own
/// thread lists in 80 ms, at the start and each time a tenth of the budget was written
const DISK_CACHE_MB: u64 = 1024;
/// The memory cache's budget, for an application that gives no folder: about 2,500 raster tiles of 25 kB
const MEMORY_CACHE_MB: usize = 64;

/// The client: its connections and its cache, which its clones share
#[derive(Clone)]
pub struct Network {
    client: Arc<Client>,
    revalidations: Arc<Revalidations>,
}

/// What asks the servers and keeps their answers, for the calling threads and for those of `Revalidations`
struct Client {
    agent: ureq::Agent,
    /// Says which application asks: the servers' answers may vary with it
    user_agent: Box<str>,
    /// None: every request goes to the network
    cache: Option<Arc<dyn Cache>>,
    /// The version (`Record::version`) of the files read by ranges, as their servers last named it, by the hash of
    /// their URL: a range kept from another version is not mixed with the new ones. None for a file without versions
    file_versions: Mutex<HashMap<u64, Option<String>>>,
    /// The servers that failed (`url::origin`), and until when the answers held for them are given without asking
    paused: Mutex<HashMap<String, Instant>>,
}

/// What is asked: a URL, or a range of its bytes
#[derive(Clone, Copy)]
struct Get<'a> {
    url: &'a str,
    range: Option<&'a Range<u64>>,
}

impl<'a> Get<'a> {
    fn new(url: &'a str, range: Option<&'a Range<u64>>) -> Self {
        Self { url, range }
    }

    /// Its key in the cache: a range is kept apart from the file and from the file's other ranges
    fn key(&self) -> Cow<'a, str> {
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
    /// A range of another version of its file than the one its server last named: never given without its server's word
    of_another_version: bool,
}

impl Kept {
    fn freshness(&self) -> Freshness {
        if self.of_another_version {
            Freshness::Expired
        } else {
            self.record.freshness(unix_seconds())
        }
    }

    /// Whether it is given, once expired, for a server that does not answer or fails (RFC 9111, 4.2.4 and 4.3.3): a
    /// map seen before is drawn offline
    fn stands_for_a_failure(&self) -> bool {
        !self.record.must_revalidate && !self.of_another_version
    }
}

/// What a server answered, past its redirects
struct Received {
    /// The hash of the URL that answered, where the redirects led
    url_hash: u64,
    status: u16,
    headers: HeaderMap,
    body: Vec<u8>,
    /// When it was asked, in seconds since 1970
    asked_at: u64,
    redirects: Redirects,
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
        Self {
            client: Arc::new(Client::new(user_agent, cache)),
            revalidations: Arc::default(),
        }
    }

    /// The answer to a GET of `url`, on this thread; `range`: those bytes only (a range request, 206 when the server
    /// takes it); `reload`: past the cache. None for no answer
    #[must_use]
    pub fn answer(&self, url: &str, range: Option<&Range<u64>>, reload: bool) -> Option<Answer> {
        self.get(Get::new(url, range), reload, None).ok()
    }

    /// The answer from the cache when it may be given, else from the server
    fn get(&self, get: Get<'_>, reload: bool, timeout: Option<Timeout>) -> Result<Answer, ureq::Error> {
        let kept = if reload { None } else { self.client.kept(get) };
        let Some(mut kept) = kept else {
            return self.client.ask(get, None, timeout);
        };

        match kept.freshness() {
            Freshness::Fresh => {}
            Freshness::StaleWhileRevalidate => {
                if !self.client.is_paused(get.url) {
                    self.revalidations.add(&self.client, get);
                }
            }
            Freshness::Expired if !kept.stands_for_a_failure() => {
                return self.client.ask(get, Some(&mut kept), timeout);
            }
            Freshness::Expired => {
                if !self.client.is_paused(get.url) {
                    let timeout = timeout.map_or(HELD_TIMEOUT, |asked| Timeout {
                        answer: asked.answer.min(HELD_TIMEOUT.answer),
                        body: asked.body.min(HELD_TIMEOUT.body),
                    });
                    let answer = self.client.ask(get, Some(&mut kept), Some(timeout));

                    if !has_failed(&answer) {
                        return answer;
                    }
                    if matches!(answer, Err(ureq::Error::Timeout(_))) {
                        self.revalidations.add(&self.client, get);
                    }
                }
            }
        }

        Ok(Answer::new(get.kept_status(), kept.body))
    }

    /// The body of a GET of `request.url` on this thread, as `Fetch` gives it
    ///
    /// # Errors
    ///
    /// An error status, no answer, past `request.timeout`
    pub fn get_blocking(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        let get = Get::new(&request.url, request.range.as_ref());
        let answer = self
            .get(get, request.reload, request.timeout)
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

impl Client {
    fn new(user_agent: &str, cache: Option<Arc<dyn Cache>>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_resolve(Some(SILENCE))
            .timeout_connect(Some(SILENCE))
            .timeout_send_request(Some(SILENCE))
            .timeout_recv_response(Some(SILENCE))
            .timeout_per_read(Some(SILENCE))
            .http_status_as_error(false)
            // Followed here (`receive`), which reads how long each stands
            .max_redirects(0)
            .max_idle_connections_per_host(IDLE_CONNECTIONS)
            .user_agent(user_agent)
            .build()
            .new_agent();

        Self {
            agent,
            user_agent: user_agent.into(),
            cache,
            file_versions: Mutex::default(),
            paused: Mutex::default(),
        }
    }

    /// The answer the cache holds, whether or not it may still be given
    fn kept(&self, get: Get<'_>) -> Option<Kept> {
        let cache = self.cache.as_deref()?;
        let mut body = cache.read(&get.key())?;
        let record = Record::take_from(&mut body)?;

        // Given to another version of the application, and the server says it may differ
        if record
            .user_agent
            .as_deref()
            .is_some_and(|given_to| given_to != &*self.user_agent)
        {
            return None;
        }

        let of_another_version = get.range.is_some() && self.is_of_another_version(cache, get.url, &record);

        Some(Kept {
            body,
            record,
            of_another_version,
        })
    }

    /// Whether the server last named another version of the file at `url` than the one of `record`, in this run or in
    /// an earlier one, whose note is read from the cache once. Without a note, the first range read says the version
    fn is_of_another_version(&self, cache: &dyn Cache, url: &str, record: &Record) -> bool {
        let differs = |named: &Option<String>| named.is_some() && record.version() != named.as_deref();
        let hash = fnv1a(url.as_bytes());

        if let Some(named) = locked(&self.file_versions).get(&hash) {
            return differs(named);
        }

        let noted = cache
            .read(&version_key(url))
            .and_then(|version| String::from_utf8(version).ok())
            .or_else(|| record.version().map(str::to_owned));

        differs(locked(&self.file_versions).entry(hash).or_insert(noted))
    }

    /// Whether the server of `url` failed a short time ago
    fn is_paused(&self, url: &str) -> bool {
        locked(&self.paused)
            .get(origin(url))
            .is_some_and(|until| Instant::now() < *until)
    }

    /// Asks the server, and keeps its answer when it may be; `kept`: what the cache holds, which the server may
    /// confirm (304) rather than send again, its body then taken for the answer. A failure pauses the server
    fn ask(&self, get: Get<'_>, kept: Option<&mut Kept>, timeout: Option<Timeout>) -> Result<Answer, ureq::Error> {
        let answer = self
            .receive(get, kept.as_deref(), timeout)
            .map(|received| self.accept(get, kept, received));

        if has_failed(&answer) {
            let pause = answer
                .as_ref()
                .ok()
                .and_then(|answer| Duration::try_from_secs_f64(answer.retry_after?).ok())
                .map_or(PAUSE, |retry_after| retry_after.min(PAUSE_MAX));

            locked(&self.paused).insert(origin(get.url).to_owned(), Instant::now() + pause);
        }

        answer
    }

    /// What the server answers, its redirects followed
    fn receive(&self, get: Get<'_>, kept: Option<&Kept>, timeout: Option<Timeout>) -> Result<Received, ureq::Error> {
        let start = Instant::now();
        let mut url = Cow::Borrowed(get.url);
        let mut redirects = Redirects::NONE;

        for _ in 0..=REDIRECTS_MAX {
            let asked_at = unix_seconds();
            let timeout = timeout.map(|asked| Timeout {
                body: asked.body.saturating_sub(start.elapsed()),
                ..asked
            });
            let mut response = self.request(&url, get.range, kept, timeout).call()?;
            let status = response.status().as_u16();
            // A redirect's too, so that its connection serves again. Whole whatever its size, as the browser's
            // `fetch`: it grows as it comes, not from the length announced
            let body = response.body_mut().with_config().limit(u64::MAX).read_to_vec()?;
            let headers = std::mem::take(response.headers_mut());
            let location = headers.get("location").and_then(|location| location.to_str().ok());

            if matches!(status, 301..=303 | 307 | 308)
                && let Some(location) = location
            {
                redirects = redirects.with(status, &headers, asked_at, unix_seconds());
                url = Cow::Owned(resolve(&url, location));
                continue;
            }

            return Ok(Received {
                url_hash: fnv1a(url.as_bytes()),
                status,
                headers,
                body,
                asked_at,
                redirects,
            });
        }

        Err(ureq::Error::TooManyRedirects)
    }

    /// The answer to give for what was received, kept when it may be
    fn accept(&self, get: Get<'_>, kept: Option<&mut Kept>, mut received: Received) -> Answer {
        if received.status == 304
            && let Some(kept) = kept
        {
            received.body = std::mem::take(&mut kept.body);
            self.keep(get, &mut received, Some(&kept.record));

            return Answer::new(get.kept_status(), received.body);
        }

        if received.status == get.kept_status() {
            self.keep(get, &mut received, None);
        } else if matches!(received.status, 204 | 404 | 410)
            && let Some(cache) = &self.cache
        {
            // Nothing there any more: neither is what was kept of it. The cache holds bodies alone, not statuses: a 204
            // is asked again, though HTTP lets it be kept (https://www.rfc-editor.org/rfc/rfc9110#section-15.3.5)
            cache.remove(&get.key());
        }

        // Whole seconds; the other form RFC 9110 allows, a date, is not read
        let retry_after = received
            .headers
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u32>().ok())
            .map(f64::from);

        Answer {
            status: received.status,
            body: received.body,
            retry_after,
        }
    }

    /// The request of `range` of `url`, which the server may answer with 304 when it is about `kept`
    fn request(
        &self,
        url: &str,
        range: Option<&Range<u64>>,
        kept: Option<&Kept>,
        timeout: Option<Timeout>,
    ) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
        let mut request = self.agent.get(url);

        if let Some(range) = range {
            // A piece of a file is asked uncompressed, as browsers do: a part of a compressed body cannot be decoded,
            // and some servers give the whole file when compression is offered
            // (https://fetch.spec.whatwg.org/#http-network-or-cache-fetch)
            request = request
                .header("Range", range_header(range))
                .header("Accept-Encoding", "identity");
        }
        // Only the URL that gave what is kept can confirm it: a redirect may lead to another file since
        let kept = kept.filter(|kept| kept.record.url_hash == fnv1a(url.as_bytes()));

        if let Some(etag) = kept.and_then(|kept| kept.record.etag.as_ref()) {
            request = request.header("If-None-Match", etag);
        }
        if let Some(last_modified) = kept.and_then(|kept| kept.record.last_modified.as_ref()) {
            request = request.header("If-Modified-Since", last_modified);
        }

        let Some(Timeout { answer, body }) = timeout else {
            return request;
        };

        // Each step until the answer's head within `answer`, as a hung server is given up in the browser; the whole
        // body within `body`
        request
            .config()
            .timeout_resolve(Some(answer))
            .timeout_connect(Some(answer))
            .timeout_send_request(Some(answer))
            .timeout_recv_response(Some(answer))
            .timeout_global(Some(body))
            .build()
    }

    /// Keeps an answer just received, or renews the one it confirms, when its headers allow it; else lets go of what
    /// the cache held in its place
    fn keep(&self, get: Get<'_>, received: &mut Received, confirmed: Option<&Record>) {
        let Some(cache) = &self.cache else { return };
        let record = Record::new(
            &received.headers,
            &self.user_agent,
            received.url_hash,
            received.asked_at,
            unix_seconds(),
            confirmed,
        );
        let record = record.filter(|_| received.body.len() <= cache.largest_entry());
        let Some(record) = record.map(|record| record.limited_to(received.redirects)) else {
            cache.remove(&get.key());

            return;
        };

        if get.range.is_some()
            && let Some(version) = record.version()
        {
            let named = Some(version.to_owned());
            let before = locked(&self.file_versions).insert(fnv1a(get.url.as_bytes()), named.clone());

            if before != Some(named) {
                cache.write(&version_key(get.url), version.as_bytes());
            }
        }

        // Asked again each time whatever its record says: nothing to write for a 304 that changes nothing else
        if confirmed.is_some_and(|before| record.is_always_expired() && record.differs_only_by_date(before)) {
            return;
        }

        // The record goes after the body for the time of the writing: a large body is not copied
        let body_bytes = received.body.len();

        record.append_to(&mut received.body);
        cache.write(&get.key(), &received.body);
        received.body.truncate(body_bytes);
    }
}

/// The key of the note, in the cache, of the version of the file at `url`
fn version_key(url: &str) -> String {
    format!("{url}#version")
}

/// Whether the server did not answer, or answered that it cannot for now (429, 5xx)
fn has_failed(answer: &Result<Answer, ureq::Error>) -> bool {
    answer
        .as_ref()
        .map_or(true, |answer| answer.status == 429 || answer.status >= 500)
}

/// What `mutex` holds, even after a thread panicked with it: these locks guard caches and queues, where the worst is an
/// answer asked again. None is held while a file is read or a server asked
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
