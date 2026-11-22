//! The requests, made in-process: a pool of threads making blocking HTTPS requests (`ureq`: rustls, gzip, the proxy of
//! `https_proxy`), a cache on disk standing for the browser's HTTP cache, the engine's raster requests answered through
//! its native host's `Network` port. A request the engine aborts before a thread takes it is never made; each answer
//! wakes the event loop.

use isard_wgpu::host::native::{Abort, Answer as NetworkAnswer, LocalFuture, Network};
use isard_wgpu::host::{Aborts, fnv1a};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;

/// Threads making the engine's requests, a blocking request each: the orthophotos, the relief and the labels share
/// them (the buildings have their own). 24, as many as a raster layer asks at once (`LoadingProfile::raster_requests`):
/// after a fast flight over the orthophotos on the globe, everything in view loads in 1.1 to 1.3 s, 1.3 to 2.0 s with 8
const THREADS: usize = 24;
/// The largest body read (a tile is some kilobytes, a style or a TileJSON less)
const BODY_LIMIT: u64 = 32 << 20;
/// A request with no answer by then is a network error
const TIMEOUT: Duration = Duration::from_secs(30);

/// An answer: its status and body; None for a network error
pub type Answer = Option<(u16, Vec<u8>)>;

/// Wakes the event loop once an answer is in (an `EventLoopProxy`'s event)
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// The client: its connections, the cache on disk, the threads answering the engine
#[derive(Clone)]
pub struct Http {
    agent: ureq::Agent,
    cache: Option<PathBuf>,
}

impl Http {
    /// A client keeping its answers in `cache` (none: every request goes to the network)
    pub fn new(cache: Option<PathBuf>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .max_idle_connections_per_host(THREADS)
            .user_agent(concat!("isard-native/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();

        if let Some(dir) = &cache {
            let _ = std::fs::create_dir_all(dir);
        }

        Self { agent, cache }
    }

    /// The answer to a GET of `url`, on this thread; `range`: those bytes only (a range request); `reload`: past the
    /// cache
    pub fn get(&self, url: &str, range: Option<&std::ops::Range<u64>>, reload: bool) -> Answer {
        self.answer(url, range, reload).map(|a| (a.status, a.body))
    }

    /// The same, with the seconds a 429 asks to wait (`Retry-After`), as the engine's network gives it
    pub fn answer(&self, url: &str, range: Option<&std::ops::Range<u64>>, reload: bool) -> Option<NetworkAnswer> {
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

        if !reload && let Some(bytes) = cached.as_ref().and_then(|path| std::fs::read(path).ok()) {
            return Some(NetworkAnswer::new(kept, bytes));
        }

        let request = self.agent.get(url);
        let request = match range {
            Some(range) => request.header(
                "Range",
                format!("bytes={}-{}", range.start, range.end.saturating_sub(1)),
            ),
            None => request,
        };
        let mut response = request.call().ok()?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<f64>().ok());
        let body = response.body_mut().with_config().limit(BODY_LIMIT).read_to_vec().ok()?;

        // Only the tiles that are there: a missing one or an error asked again next time, as a browser's cache does
        if status == kept
            && let Some(path) = &cached
        {
            let _ = std::fs::write(path, &body);
        }

        Some(NetworkAnswer {
            status,
            body,
            retry_after,
        })
    }
}

/// The cache's folder for this user (the platform's caches: `~/Library/Caches` on Apple's systems, the app's own on iOS, `$XDG_CACHE_HOME` or
/// `~/.cache` on Linux, `%LOCALAPPDATA%` on Windows)
pub fn cache_folder() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let base = if cfg!(target_vendor = "apple") {
        var("HOME").map(|home| home.join("Library/Caches"))
    } else if cfg!(windows) {
        var("LOCALAPPDATA")
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|home| home.join(".cache")))
    };

    base.map(|dir| dir.join("isard-native"))
}

/// What a thread delivers: the answer, or none (a network error)
type Delivered = Option<NetworkAnswer>;

/// An answer on its way from a thread
#[derive(Default)]
struct Slot {
    /// Delivered once the thread is done
    answer: Mutex<Option<Delivered>>,
    /// The engine let it go: not asked for if not yet
    dropped: AtomicBool,
}

/// A request waiting for a thread
struct Job {
    url: String,
    range: Option<std::ops::Range<u64>>,
    reload: bool,
    slot: Arc<Slot>,
}

/// The engine's network: its requests queued for the threads, in the order they come
pub struct Requests {
    jobs: Sender<Job>,
}

impl Requests {
    /// The threads of `http`, `wake` called once each answer is in
    pub fn new(http: &Http, wake: &Wake) -> Self {
        let (jobs, queue) = channel::<Job>();
        let queue = Arc::new(Mutex::new(queue));

        for n in 0..THREADS {
            let (http, wake, queue) = (http.clone(), wake.clone(), queue.clone());

            std::thread::Builder::new()
                .name(format!("isard requests {n}"))
                .spawn(move || serve(&http, &wake, &queue))
                .expect("a thread for the requests");
        }

        Self { jobs }
    }
}

/// A thread's loop: the next request not dropped, its answer, the event loop woken
fn serve(http: &Http, wake: &Wake, queue: &Mutex<Receiver<Job>>) {
    loop {
        let Ok(job) = queue.lock().map_err(|_| ()).and_then(|q| q.recv().map_err(|_| ())) else {
            return;
        };

        if job.slot.dropped.load(Ordering::Relaxed) {
            continue;
        }

        let answer = http.answer(&job.url, job.range.as_ref(), job.reload);

        if let Ok(mut slot) = job.slot.answer.lock() {
            *slot = Some(answer);
        }
        wake();
    }
}

/// The answer's future: dropped (the engine let the request go) before a thread takes it, never asked for
struct Pending(Arc<Slot>);

impl Drop for Pending {
    fn drop(&mut self) {
        self.0.dropped.store(true, Ordering::Relaxed);
    }
}

impl Network for Requests {
    fn get(
        &self,
        url: &str,
        range: Option<std::ops::Range<u64>>,
        reload: bool,
        abort: &Abort,
    ) -> LocalFuture<Option<NetworkAnswer>> {
        let pending = Pending(Arc::default());
        let job = Job {
            url: url.to_owned(),
            range,
            reload,
            slot: pending.0.clone(),
        };

        if self.jobs.send(job).is_err() {
            return Box::pin(std::future::ready(None));
        }

        let abort = abort.clone();

        Box::pin(std::future::poll_fn(move |_| {
            if abort.aborted() {
                return Poll::Ready(None);
            }

            match pending.0.answer.lock().ok().and_then(|mut a| a.take()) {
                Some(answer) => Poll::Ready(answer),
                None => Poll::Pending,
            }
        }))
    }
}

/// Answers for a thread: the last `capacity` of them by URL, each fetched once however many ask for it at the same
/// time (the vector tiles of a level past the source's deepest share their source tile)
pub struct Shared {
    http: Http,
    capacity: usize,
    entries: Mutex<VecDeque<(String, Arc<std::sync::OnceLock<Answer>>)>>,
}

impl Shared {
    /// The last `capacity` answers of `http`
    pub fn new(http: Http, capacity: usize) -> Self {
        Self {
            http,
            capacity,
            entries: Mutex::new(VecDeque::new()),
        }
    }

    /// The answer to a GET of `url`, made once
    pub fn get(&self, url: &str) -> Answer {
        let entry = {
            let Ok(mut entries) = self.entries.lock() else {
                return self.http.get(url, None, false);
            };

            if let Some((_, entry)) = entries.iter().find(|(u, _)| u == url) {
                entry.clone()
            } else {
                let entry = Arc::new(std::sync::OnceLock::new());

                entries.push_back((url.to_owned(), entry.clone()));
                if entries.len() > self.capacity {
                    entries.pop_front();
                }

                entry
            }
        };

        let answer = entry.get_or_init(|| self.http.get(url, None, false)).clone();

        // A failure asked again next time
        if !matches!(answer, Some((200, _)))
            && let Ok(mut entries) = self.entries.lock()
        {
            entries.retain(|(_, e)| !Arc::ptr_eq(e, &entry));
        }

        answer
    }
}
