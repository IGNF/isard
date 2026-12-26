//! The map's requests on a pool of threads, through isard's native network (`isard_system::native::Network`: HTTPS,
//! a cache on disk), answered as a thread that never waits asks them (`isard_system::native::local::LocalNetwork`): a request the map aborts before a thread
//! takes it is never made; each answer wakes the event loop. And the vector tiles' answers shared by the threads that
//! ask for the same tile at once (`Shared`, a `Fetch` port).

use isard_layers::xyz::download::{ATTEMPTS, RETRY_PAUSE};
use isard_system::native::Network;
use isard_system::native::local::{Abort, LocalFuture, LocalNetwork};
use isard_system::{Answer, Clock, Fetch, FetchError, Request};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::Poll;

/// Threads making the map's requests, a blocking request each: the orthophotos, the relief and the labels share
/// them (the buildings have their own). 24, as many as a raster layer asks at once (`LoadingProfile::raster_requests`):
/// after a fast flight over the orthophotos on the globe, everything in view loads in 1.1 to 1.3 s, 1.3 to 2.0 s with 8
const THREADS: usize = 24;

/// What the application says it is in its requests
pub const USER_AGENT: &str = concat!("isard-native/", env!("CARGO_PKG_VERSION"));

/// Wakes the event loop once an answer is in (an `EventLoopProxy`'s event)
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// What a thread delivers: the answer, or none (a network error)
type Delivered = Option<Answer>;

/// An answer on its way from a thread
#[derive(Default)]
struct Slot {
    /// Delivered once the thread is done
    answer: Mutex<Option<Delivered>>,
    /// The map let it go: not asked for if not yet
    dropped: AtomicBool,
}

/// A request waiting for a thread
struct Job {
    url: String,
    range: Option<std::ops::Range<u64>>,
    reload: bool,
    slot: Arc<Slot>,
}

/// The map's network: its requests queued for the threads, in the order they come
pub struct Requests {
    jobs: Sender<Job>,
}

impl Requests {
    /// The threads of `network`, `wake` called once each answer is in
    pub fn new(network: &Network, wake: &Wake) -> Self {
        let (jobs, queue) = channel::<Job>();
        let queue = Arc::new(Mutex::new(queue));

        for n in 0..THREADS {
            let (network, wake, queue) = (network.clone(), wake.clone(), queue.clone());

            std::thread::Builder::new()
                .name(format!("isard requests {n}"))
                .spawn(move || serve(&network, &wake, &queue))
                .expect("a thread for the requests");
        }

        Self { jobs }
    }
}

/// A thread's loop: the next request not dropped, its answer, the event loop woken
fn serve(network: &Network, wake: &Wake, queue: &Mutex<Receiver<Job>>) {
    loop {
        let Ok(job) = queue.lock().map_err(|_| ()).and_then(|q| q.recv().map_err(|_| ())) else {
            return;
        };

        if job.slot.dropped.load(Ordering::Relaxed) {
            continue;
        }

        let answer = network.answer(&job.url, job.range.as_ref(), job.reload);

        if let Ok(mut slot) = job.slot.answer.lock() {
            *slot = Some(answer);
        }
        wake();
    }
}

/// The answer's future: dropped (the map let the request go) before a thread takes it, never asked for
struct Pending(Arc<Slot>);

impl Drop for Pending {
    fn drop(&mut self) {
        self.0.dropped.store(true, Ordering::Relaxed);
    }
}

impl LocalNetwork for Requests {
    fn get(
        &self,
        url: &str,
        range: Option<std::ops::Range<u64>>,
        reload: bool,
        abort: &Abort,
    ) -> LocalFuture<Option<Answer>> {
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

/// What a request got: its body, nothing there, or its error
type Fetched = Result<Option<Vec<u8>>, FetchError>;

/// The answers of `network` for the application's threads: the last `capacity` of them by URL, each fetched once
/// however many ask for it at the same time (the vector tiles of a level past the source's deepest share their source
/// tile). A request blocks the thread that asks
pub struct Shared {
    network: Network,
    capacity: usize,
    entries: Mutex<VecDeque<(String, Arc<OnceLock<Fetched>>)>>,
}

impl Shared {
    /// The last `capacity` answers of `network`
    #[must_use]
    pub fn new(network: Network, capacity: usize) -> Self {
        Self {
            network,
            capacity,
            entries: Mutex::new(VecDeque::new()),
        }
    }

    /// The body of a GET of `request.url` on this thread, fetched once however many threads ask for it at once
    ///
    /// # Errors
    ///
    /// An error status, no answer, past `request.timeout`
    pub fn get_blocking(&self, request: &Request) -> Fetched {
        let url = &request.url;
        let Ok(mut entries) = self.entries.lock() else {
            return self.network.get_blocking(request);
        };
        let entry = if let Some((_, entry)) = entries.iter().find(|(u, _)| u == url) {
            entry.clone()
        } else {
            let entry = Arc::new(OnceLock::new());

            entries.push_back((url.clone(), entry.clone()));
            if entries.len() > self.capacity {
                entries.pop_front();
            }

            entry
        };

        drop(entries);

        let fetched = entry.get_or_init(|| self.network.get_blocking(request)).clone();

        // A failure asked again next time
        if !matches!(fetched, Ok(Some(_)))
            && let Ok(mut entries) = self.entries.lock()
        {
            entries.retain(|(_, e)| !Arc::ptr_eq(e, &entry));
        }

        fetched
    }
}

impl Fetch for Shared {
    type Body = Vec<u8>;

    #[expect(
        clippy::unused_async_trait_impl,
        reason = "a native request blocks the thread that polls it, made when first polled"
    )]
    async fn fetch(&self, request: &Request) -> Fetched {
        self.get_blocking(request)
    }
}

/// The requests of `fetch` asked again when they fail for a passing reason, with the pauses and the number of attempts
/// of the tiles' (`isard_layers::xyz::download`): for a file nothing asks for again later, as a style's sprites. The
/// pause is `clock`'s
pub struct Retried<'a, F, C> {
    /// What the requests go through
    pub fetch: &'a F,
    /// What the pauses are waited on
    pub clock: C,
}

impl<F: Fetch, C: Clock> Fetch for Retried<'_, F, C> {
    type Body = F::Body;

    async fn fetch(&self, request: &Request) -> Result<Option<F::Body>, FetchError> {
        for attempt in 1..ATTEMPTS {
            match self.fetch.fetch(request).await {
                Err(error) if may_pass(&error) => self.clock.sleep(RETRY_PAUSE * attempt).await,
                answer => return answer,
            }
        }

        self.fetch.fetch(request).await
    }
}

/// Whether the same request may succeed a moment later: no answer, too many requests, the server's own failure. Not a
/// time-out, which has already waited long
const fn may_pass(error: &FetchError) -> bool {
    matches!(error, FetchError::Network(_) | FetchError::Status(429 | 500..))
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_system::native::block_on;
    use std::cell::RefCell;
    use std::time::Duration;

    /// Answers in turn, and the pauses between them
    #[derive(Default)]
    struct Script {
        answers: RefCell<VecDeque<Fetched>>,
        pauses: RefCell<Vec<Duration>>,
    }

    impl Fetch for Script {
        type Body = Vec<u8>;

        #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
        async fn fetch(&self, _: &Request) -> Fetched {
            self.answers.borrow_mut().pop_front().expect("one request too many")
        }
    }

    impl Clock for &Script {
        fn now(&self) -> f64 {
            0.0
        }

        async fn sleep(&self, duration: Duration) {
            self.pauses.borrow_mut().push(duration);
        }
    }

    /// What a request answered in turn by `answers` gets, how many answers are left and the pauses
    fn retried(answers: Vec<Fetched>) -> (Fetched, usize, Vec<Duration>) {
        let script = Script {
            answers: RefCell::new(answers.into()),
            ..Script::default()
        };
        let requests = Retried {
            fetch: &script,
            clock: &script,
        };
        let fetched = block_on(requests.fetch(&Request::new("https://s/sprite.json".to_owned())));

        (fetched, script.answers.borrow().len(), script.pauses.take())
    }

    #[test]
    fn a_request_without_an_answer_is_asked_again_after_a_pause_three_times_in_all() {
        let reset = || Err(FetchError::Network("reset".to_owned()));

        assert_eq!(
            retried(vec![reset(), Err(FetchError::Status(503)), Ok(Some(vec![1]))]),
            (Ok(Some(vec![1])), 0, vec![RETRY_PAUSE, RETRY_PAUSE * 2])
        );
        assert_eq!(
            retried(vec![reset(), reset(), reset(), Ok(None)]),
            (reset(), 1, vec![RETRY_PAUSE, RETRY_PAUSE * 2])
        );
    }

    #[test]
    fn a_file_the_server_does_not_have_or_refuses_is_asked_once() {
        for answer in [Ok(None), Err(FetchError::Status(403)), Err(FetchError::TimedOut)] {
            assert_eq!(retried(vec![answer.clone(), Ok(None)]), (answer, 1, Vec::new()));
        }
    }
}
