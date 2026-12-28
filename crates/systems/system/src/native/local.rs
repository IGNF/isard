//! What the application's thread does natively without waiting: its tasks (`spawn`), each run as far as it goes when
//! the application calls `run_tasks` (in its event loop, or until the map is loaded), as a browser runs a page's
//! promises; its clock (`Local`), whose wait leaves the thread free; and the network as that thread asks it
//! (`LocalNetwork`): it answers later, so that an application runs its requests on threads of its own, and a request
//! no longer wanted is given up through its `Abort`.

use crate::ports::clock::Clock;
use crate::ports::fetch::{Answer, Fetch, FetchError, Request, has_body};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

/// A task or an answer on its way, on this thread
pub type LocalFuture<T> = Pin<Box<dyn Future<Output = T>>>;

thread_local! {
    /// This thread's tasks (`spawn`), run by `run_tasks`
    static TASKS: RefCell<Vec<LocalFuture<()>>> = const { RefCell::new(Vec::new()) };
}

/// Starts a task on this thread: it runs at the next `run_tasks`, to its end over as many calls as it waits
pub fn spawn(task: impl Future<Output = ()> + 'static) {
    TASKS.with(|tasks| tasks.borrow_mut().push(Box::pin(task)));
}

/// Runs this thread's tasks as far as they go now (answers arrived, waits over), each task polled once: tasks they
/// started run at the next call. The tasks left
pub fn run_tasks() -> usize {
    let mut tasks = TASKS.with(RefCell::take);
    let mut context = Context::from_waker(Waker::noop());

    tasks.retain_mut(|task| task.as_mut().poll(&mut context).is_pending());
    TASKS.with(|t| {
        let mut started = t.borrow_mut();

        tasks.append(&mut started);
        *started = tasks;

        started.len()
    })
}

/// The time of a thread that runs tasks (`run_tasks`): a wait is over at the first `run_tasks` past its end, the
/// thread never blocked
#[derive(Clone, Copy, Debug, Default)]
pub struct Local;

impl Clock for Local {
    fn now(&self) -> f64 {
        super::now()
    }

    fn sleep(&self, duration: Duration) -> impl Future<Output = ()> {
        let until = super::now() + duration.as_secs_f64() * 1000.0;

        std::future::poll_fn(move |_| {
            if super::now() >= until {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
    }
}

/// The abort of a request: whoever answers it checks `aborted`
#[derive(Clone, Debug, Default)]
pub struct Abort(Rc<Cell<bool>>);

impl Abort {
    /// Gives the request up
    pub fn abort(&self) {
        self.0.set(true);
    }

    /// Whether the request was given up
    #[must_use]
    pub fn aborted(&self) -> bool {
        self.0.get()
    }
}

/// The network as a thread that runs tasks asks it: a whole answer (`Answer`: its status, its body, a 429's
/// `Retry-After`), later
pub trait LocalNetwork {
    /// The answer to a GET of `url`, its status and body; None for a network error. `range`: its bytes from the
    /// start to the end of the range only (an HTTP range request, 206 when the server takes it: a point cloud's head,
    /// pages and nodes); `reload`: past any cache
    fn get(&self, url: &str, range: Option<Range<u64>>, reload: bool, abort: &Abort) -> LocalFuture<Option<Answer>>;
}

/// A `LocalNetwork` as the `Fetch` port, its requests given up with `abort`: what reads a file in place (a tile
/// archive, a COG) asks the file's ranges through it
pub struct LocalFetch<'a> {
    /// The network asked
    pub network: Rc<dyn LocalNetwork>,
    /// Gives its requests up
    pub abort: &'a Abort,
}

impl Fetch for LocalFetch<'_> {
    type Body = Vec<u8>;

    /// The answer comes whole: when its server started to answer is not known, so that of the request's timeouts only
    /// the body's counts
    async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        let mut answer = self
            .network
            .get(&request.url, request.range.clone(), request.reload, self.abort);
        let mut late = pin!(async {
            match request.timeout {
                Some(timeout) => Local.sleep(timeout.body).await,
                None => std::future::pending().await,
            }
        });
        let answered = std::future::poll_fn(|context| {
            if let Poll::Ready(answer) = answer.as_mut().poll(context) {
                return Poll::Ready(Ok(answer));
            }

            late.as_mut().poll(context).map(|()| Err(FetchError::TimedOut))
        })
        .await?;
        let Some(Answer { status, body, .. }) = answered else {
            return Err(if self.abort.aborted() {
                FetchError::Aborted
            } else {
                FetchError::Network("no answer".to_owned())
            });
        };

        Ok(has_body(status)?.then_some(body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Timeout;
    use crate::native::block_on;

    #[test]
    fn a_task_runs_when_the_thread_runs_its_tasks_and_one_it_starts_at_the_next_run() {
        let steps = Rc::new(RefCell::new(Vec::new()));
        let (outer, inner) = (steps.clone(), steps.clone());

        spawn(async move {
            outer.borrow_mut().push("outer");
            spawn(async move { inner.borrow_mut().push("inner") });
        });

        assert!(steps.borrow().is_empty());
        assert_eq!(run_tasks(), 1);
        assert_eq!(*steps.borrow(), ["outer"]);
        assert_eq!(run_tasks(), 0);
        assert_eq!(*steps.borrow(), ["outer", "inner"]);
    }

    #[test]
    fn a_wait_leaves_the_thread_free_and_ends_once_its_time_is_past() {
        let done = Rc::new(Cell::new(false));
        let waited = done.clone();
        let start = Local.now();

        spawn(async move {
            Local.sleep(Duration::from_millis(20)).await;
            waited.set(true);
        });

        assert_eq!(run_tasks(), 1);
        assert!(!done.get());

        while run_tasks() > 0 {
            std::thread::sleep(Duration::from_millis(1));
        }

        assert!(done.get());
        assert!(Local.now() - start >= 20.0);
    }

    /// Answers every URL with the status its last path segment names
    struct Statuses;

    impl LocalNetwork for Statuses {
        fn get(&self, url: &str, _: Option<Range<u64>>, _: bool, abort: &Abort) -> LocalFuture<Option<Answer>> {
            let status = url.rsplit('/').next().and_then(|name| name.parse().ok());
            let answer = status
                .filter(|_| !abort.aborted())
                .map(|status| Answer::new(status, b"body".to_vec()));

            Box::pin(async move { answer })
        }
    }

    #[test]
    fn a_local_network_fetches_a_body_nothing_or_an_error_as_the_port_says() {
        let abort = Abort::default();
        let fetch = LocalFetch {
            network: Rc::new(Statuses),
            abort: &abort,
        };
        let get = |url: &str| block_on(fetch.fetch(&Request::new(url)));

        assert_eq!(get("https://example.test/200"), Ok(Some(b"body".to_vec())));
        assert_eq!(get("https://example.test/404"), Ok(None));
        assert_eq!(get("https://example.test/503"), Err(FetchError::Status(503)));
        assert_eq!(
            get("https://example.test/none"),
            Err(FetchError::Network("no answer".to_owned()))
        );

        abort.abort();
        assert!(abort.aborted());
        assert_eq!(get("https://example.test/200"), Err(FetchError::Aborted));
    }

    /// Never answers
    struct Hung;

    impl LocalNetwork for Hung {
        fn get(&self, _: &str, _: Option<Range<u64>>, _: bool, _: &Abort) -> LocalFuture<Option<Answer>> {
            Box::pin(std::future::pending())
        }
    }

    #[test]
    fn a_request_past_its_time_is_given_up() {
        let abort = Abort::default();
        let fetch = LocalFetch {
            network: Rc::new(Hung),
            abort: &abort,
        };
        let request = Request {
            timeout: Some(Timeout {
                answer: Duration::ZERO,
                body: Duration::from_millis(5),
            }),
            ..Request::new("https://example.test/hung")
        };
        let mut fetched = pin!(fetch.fetch(&request));
        let mut context = Context::from_waker(Waker::noop());

        assert!(fetched.as_mut().poll(&mut context).is_pending());
        std::thread::sleep(Duration::from_millis(10));
        assert_eq!(fetched.poll(&mut context), Poll::Ready(Err(FetchError::TimedOut)));
    }
}
