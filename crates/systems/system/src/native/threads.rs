//! `Tasks` on native threads: a few threads take the tasks, those of `High` priority first, each running the task's
//! function on the shared state of the last `broadcast`, read once per version by the first task that needs it. A task
//! that panics answers an error, its thread going on. A task cancelled before it starts is not run; its result, or that
//! of one cancelled while it ran, is dropped.

use super::caught;
use crate::Priority;
use crate::ports::tasks::{Output, Task, Tasks};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};

/// Called by a thread once a task finished: the application asks for a frame, which takes the result
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// The shared state of one version: its bytes, read once into what the tasks use (`S`), or why it could not be
type Shared<S> = Arc<(Box<[u8]>, OnceLock<Result<S, String>>)>;

/// A task waiting for a thread, with what it reads and its flag of cancellation
struct Waiting<S> {
    task: Task,
    shared: Shared<S>,
    cancelled: Arc<AtomicBool>,
}

/// The tasks waiting, the urgent ones apart; `closed` once the `Threads` is dropped
struct Queue<S> {
    urgent: VecDeque<Waiting<S>>,
    other: VecDeque<Waiting<S>>,
    closed: bool,
}

/// The queue the threads wait on
type SharedQueue<S> = Arc<(Mutex<Queue<S>>, Condvar)>;

/// A result sent back by a thread, with the flag of its task (a task of the same id started since is another)
type Done = (u32, Arc<AtomicBool>, Output);

/// Native threads running tasks of one kind
pub struct Threads<S> {
    queue: SharedQueue<S>,
    /// Where the threads send their results, and a task failed before reaching them
    finished: Sender<Done>,
    done: Receiver<Done>,
    /// The shared state of the last broadcast; None before the first
    shared: Option<Shared<S>>,
    /// The tasks started and not finished, by id, each with its flag of cancellation
    running: HashMap<u32, Arc<AtomicBool>>,
}

impl<S: Send + Sync + 'static> Threads<S> {
    /// `count` threads named after `name`, reading each broadcast state with `read` and running each task with `run`
    /// (its input and the state read), calling `wake` after each task
    ///
    /// # Errors
    ///
    /// A thread could not be made
    pub fn new(
        count: usize,
        name: &str,
        read: impl Fn(&[u8]) -> Result<S, String> + Send + Sync + 'static,
        run: impl Fn(&[u8], &S) -> Output + Send + Sync + 'static,
        wake: &Wake,
    ) -> std::io::Result<Self> {
        let queue: SharedQueue<S> = Arc::new((
            Mutex::new(Queue {
                urgent: VecDeque::new(),
                other: VecDeque::new(),
                closed: false,
            }),
            Condvar::new(),
        ));
        let (finished, done) = channel();
        let read = Arc::new(read);
        let run = Arc::new(run);
        // Made before its threads: one the system refuses drops it, which ends those already started
        let threads = Self {
            queue,
            finished,
            done,
            shared: None,
            running: HashMap::new(),
        };

        for n in 0..count {
            let (queue, finished, wake) = (threads.queue.clone(), threads.finished.clone(), wake.clone());
            let (read, run) = (read.clone(), run.clone());

            std::thread::Builder::new()
                .name(format!("{name} {n}"))
                .spawn(move || work(&queue, &finished, &wake, &*read, &*run))?;
        }

        Ok(threads)
    }
}

/// A thread's loop: the next task, urgent first, run unless cancelled, until the `Threads` is dropped
fn work<S>(
    queue: &SharedQueue<S>,
    finished: &Sender<Done>,
    wake: &Wake,
    read: &(dyn Fn(&[u8]) -> Result<S, String> + Send + Sync),
    run: &(dyn Fn(&[u8], &S) -> Output + Send + Sync),
) {
    let (lock, ready) = &**queue;

    loop {
        let next = {
            let mut waiting = lock.lock().unwrap_or_else(PoisonError::into_inner);

            loop {
                if waiting.closed {
                    return;
                }
                if let Some(next) = waiting.urgent.pop_front().or_else(|| waiting.other.pop_front()) {
                    break next;
                }
                waiting = ready.wait(waiting).unwrap_or_else(PoisonError::into_inner);
            }
        };

        if next.cancelled.load(Ordering::Relaxed) {
            continue;
        }

        let (bytes, state) = &*next.shared;
        let output = caught(|| match state.get_or_init(|| read(bytes)) {
            Ok(state) => run(&next.task.input, state),
            Err(error) => Err(error.clone()),
        });

        if finished.send((next.task.id, next.cancelled, output)).is_err() {
            return;
        }
        wake();
    }
}

impl<S> Tasks for Threads<S> {
    fn broadcast(&mut self, _version: u32, state: &[u8]) {
        self.shared = Some(Arc::new((state.into(), OnceLock::new())));
    }

    fn start(&mut self, task: Task) {
        let id = task.id;
        let cancelled = Arc::new(AtomicBool::new(false));

        if let Some(former) = self.running.insert(id, cancelled.clone()) {
            former.store(true, Ordering::Relaxed);
        }
        // A task started before any shared state fails at once (the caller broadcasts first)
        let Some(shared) = self.shared.clone() else {
            let error = Err("a task started before the state it reads".to_owned());
            let _ = self.finished.send((id, cancelled, error));

            return;
        };
        let (lock, ready) = &*self.queue;
        let mut queue = lock.lock().unwrap_or_else(PoisonError::into_inner);
        let urgent = task.priority == Priority::High;
        let waiting = Waiting {
            task,
            shared,
            cancelled,
        };

        if urgent {
            queue.urgent.push_back(waiting);
        } else {
            queue.other.push_back(waiting);
        }
        drop(queue);
        ready.notify_one();
    }

    fn cancel(&mut self, id: u32) {
        if let Some(cancelled) = self.running.remove(&id) {
            cancelled.store(true, Ordering::Relaxed);
        }
    }

    fn forget(&mut self, _id: u32) {}

    fn finished(&mut self) -> Vec<(u32, Output)> {
        let mut results = Vec::new();

        while let Ok((id, flag, output)) = self.done.try_recv() {
            // Only the task still awaited under this id: not one cancelled, nor one replaced since
            if self.running.get(&id).is_some_and(|running| Arc::ptr_eq(running, &flag)) {
                self.running.remove(&id);
                results.push((id, output));
            }
        }

        results
    }
}

impl<S> Drop for Threads<S> {
    fn drop(&mut self) {
        let (lock, ready) = &*self.queue;

        lock.lock().unwrap_or_else(PoisonError::into_inner).closed = true;
        ready.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant};

    #[test]
    fn a_task_that_panics_answers_an_error_and_its_thread_takes_the_next() {
        let wake: Wake = Arc::new(|| {});
        let run = |input: &[u8], (): &()| -> Output {
            assert!(input != [1], "a file the decoder trips on");

            Ok(Box::from([7]))
        };
        let mut threads = Threads::new(1, "test", |_| Ok(()), run, &wake).expect("a thread");
        let until = Instant::now() + Duration::from_secs(5);
        let mut results = Vec::new();

        threads.broadcast(0, &[]);
        threads.start(task(1, &[1], Priority::High));
        threads.start(task(2, &[2], Priority::High));
        while results.len() < 2 && Instant::now() < until {
            results.extend(threads.finished());
            std::thread::sleep(Duration::from_millis(1));
        }

        assert_eq!(
            results,
            [
                (1, Err("panicked: a file the decoder trips on".to_owned())),
                (2, Ok(Box::from([7])))
            ]
        );
    }

    fn task(id: u32, input: &[u8], priority: Priority) -> Task {
        Task {
            id,
            input: input.into(),
            affinity: None,
            priority,
        }
    }

    #[test]
    fn a_result_let_go_leaves_the_tasks_started_since() {
        let wake: Wake = Arc::new(|| {});
        let run = |input: &[u8], _: &Vec<u8>| Ok(Box::from([u64::from(input[0])]));
        let mut threads = Threads::new(1, "test", |state| Ok(state.to_vec()), run, &wake).expect("a thread");

        threads.broadcast(0, &[]);
        threads.start(task(1, &[1], Priority::Auto));
        assert_eq!(wait(&mut threads, 1), [(1, Ok(Box::from([1])))]);

        // The tile of task 1 is removed while task 2 runs, then the number 1 is taken again
        threads.start(task(2, &[2], Priority::Auto));
        threads.forget(1);
        threads.start(task(1, &[3], Priority::Auto));

        assert_eq!(
            wait(&mut threads, 2),
            [(2, Ok(Box::from([2]))), (1, Ok(Box::from([3])))]
        );
    }

    /// The results of `threads` until `count` came (or a second went)
    fn wait(threads: &mut Threads<Vec<u8>>, count: usize) -> Vec<(u32, Output)> {
        let start = Instant::now();
        let mut results = Vec::new();

        while results.len() < count && start.elapsed() < Duration::from_secs(1) {
            results.extend(threads.finished());
            std::thread::sleep(Duration::from_millis(1));
        }

        results
    }

    /// A task reads the state broadcast, read once per version; each finished task wakes the application
    #[test]
    fn a_task_runs_on_the_shared_state_and_wakes_the_application() {
        let reads = Arc::new(AtomicUsize::new(0));
        let wakes = Arc::new(AtomicUsize::new(0));
        let (r, w) = (reads.clone(), wakes.clone());
        let mut threads = Threads::new(
            2,
            "test",
            move |bytes: &[u8]| {
                r.fetch_add(1, Ordering::Relaxed);
                Ok(bytes.to_vec())
            },
            |input: &[u8], state: &Vec<u8>| Ok(vec![u64::from(input[0]) + u64::from(state[0])].into()),
            &(Arc::new(move || {
                w.fetch_add(1, Ordering::Relaxed);
            }) as Wake),
        )
        .expect("threads");

        threads.broadcast(1, &[10]);
        threads.start(task(1, &[1], Priority::Auto));
        threads.start(task(2, &[2], Priority::Auto));

        let mut results = wait(&mut threads, 2);

        results.sort_by_key(|(id, _)| *id);
        assert_eq!(results, vec![(1, Ok(vec![11].into())), (2, Ok(vec![12].into()))]);
        assert_eq!(reads.load(Ordering::Relaxed), 1);
        assert_eq!(wakes.load(Ordering::Relaxed), 2);

        threads.broadcast(2, &[20]);
        threads.start(task(3, &[3], Priority::Auto));
        assert_eq!(wait(&mut threads, 1), vec![(3, Ok(vec![23].into()))]);
    }

    /// A cancelled task gives no result, a task started again under its id only the new one's; the urgent run first
    #[test]
    fn cancelled_tasks_give_nothing_and_urgent_ones_run_first() {
        let order = Arc::new(Mutex::new(Vec::new()));
        let seen = order.clone();
        let gate = Arc::new(Mutex::new(()));
        let held = gate.lock().expect("the gate");
        let g = gate.clone();
        let mut threads = Threads::new(
            1,
            "test",
            |bytes: &[u8]| Ok(bytes.to_vec()),
            move |input: &[u8], _: &Vec<u8>| {
                // The first task waits at the gate while the others queue
                drop(g.lock());
                seen.lock().expect("the order").push(input[0]);
                Ok(vec![u64::from(input[0])].into())
            },
            &(Arc::new(|| {}) as Wake),
        )
        .expect("threads");

        threads.broadcast(1, &[]);
        threads.start(task(1, &[1], Priority::Auto));
        std::thread::sleep(Duration::from_millis(20));
        threads.start(task(2, &[2], Priority::Auto));
        threads.start(task(3, &[3], Priority::High));
        threads.start(task(4, &[4], Priority::Auto));
        threads.cancel(2);
        threads.start(task(4, &[5], Priority::Auto));
        drop(held);

        let mut results = wait(&mut threads, 3);

        results.sort_by_key(|(id, _)| *id);
        assert_eq!(
            results,
            vec![
                (1, Ok(vec![1].into())),
                (3, Ok(vec![3].into())),
                (4, Ok(vec![5].into()))
            ]
        );
        assert_eq!(order.lock().expect("the order")[..2], [1, 3]);
    }

    /// A task started before any state fails, said by `finished`
    #[test]
    fn a_task_before_any_state_fails() {
        let mut threads = Threads::new(
            1,
            "test",
            |b: &[u8]| Ok(b.to_vec()),
            |_: &[u8], _: &Vec<u8>| Ok(Box::default()),
            &(Arc::new(|| {}) as Wake),
        )
        .expect("threads");

        threads.start(task(1, &[], Priority::Auto));
        assert!(matches!(threads.finished()[..], [(1, Err(_))]));
    }
}
