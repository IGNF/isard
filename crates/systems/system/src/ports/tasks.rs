//! `Tasks`: work run away from the frame's thread (the page's workers, native threads). A task is input bytes and gives
//! output bytes. A task has no kind field: one host stands for one kind of task of one layer (the vector tiles of that
//! layer), so the host knows which function to run. Tasks read a state every one of them shares (a style), sent once to
//! each worker (`broadcast`, as MapLibre sends its workers the style's layers) rather than with each task. The affinity
//! key sends the tasks of one key to the same worker, which keeps what it decoded for them (a source tile); natively it
//! is ignored. Request limits, priorities and cancellation are decided by the caller (`streaming`), not here.

use crate::Priority;
use std::collections::HashMap;

/// A task handed to `Tasks::start`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    /// Its number, which its result and `cancel` name; one at a time per number
    pub id: u32,
    /// Its input, read by the task's function
    pub input: Box<[u8]>,
    /// The tasks of the same key go to the same worker; None: any worker
    pub affinity: Option<u64>,
    /// `High`: among the first the view wants, run before the others
    pub priority: Priority,
}

/// A task's result (`Tasks::finished`): its output, or why it failed (a download, a malformed input). The
/// output is in 8-byte words rather than bytes so that the arrays it holds (f64 points, u32 indices) stay aligned: the
/// engine reads them in place (`Packed::read`), without copying them out, and a page's worker hands over the same
/// buffer as a `BigUint64Array`
pub type Output = Result<Box<[u64]>, String>;

/// Where tasks run
pub trait Tasks {
    /// The state the tasks share, `version` (bumped by each change), in place of the one before: the tasks started
    /// from now on read it
    fn broadcast(&mut self, version: u32, state: &[u8]);

    /// Runs `task`; its result comes back through `finished`
    fn start(&mut self, task: Task);

    /// Task `id` is no longer wanted: not run if not yet, its result dropped
    fn cancel(&mut self, id: u32);

    /// The result of task `id` was let go: what the host kept for it goes too (MapLibre's `removeTile`)
    fn forget(&mut self, id: u32);

    /// The tasks finished since the last call, by id (none from a page's host that hands each result over by a call of
    /// its own: the models', the vector tiles', the placed things')
    fn finished(&mut self) -> Vec<(u32, Output)>;
}

thread_local! {
    /// The tasks' numbers, unique across the layers of every kind (they share the page's decoding workers)
    static NEXT_TASK: std::cell::Cell<u32> = const { std::cell::Cell::new(1) };
}

/// A task number no other layer uses on this thread (never 0, wrapping): the layers of every kind number their tasks
/// with it, as the page's decoding workers run them all
#[must_use]
pub fn next_task_id() -> u32 {
    NEXT_TASK.with(|next| {
        let id = next.get();

        next.set(id.wrapping_add(1).max(1));

        id
    })
}

/// The tasks of one kind of a map's layers (all its 3D Tiles contents, all its point clouds): the host they run on
/// (native threads, the page's decoding workers), and the results the host gave that their layer has not taken yet,
/// by task. Each layer numbers its tasks with numbers no other layer uses, and takes its results by those numbers
/// (`take`)
#[derive(Default)]
pub struct HostedTasks {
    host: Option<Box<dyn Tasks>>,
    finished: HashMap<u32, Output>,
}

impl HostedTasks {
    /// Where the tasks run from now on; they share no state: an empty one broadcast, which a host waits for before
    /// running any
    pub fn set_host(&mut self, mut host: Box<dyn Tasks>) {
        host.broadcast(0, &[]);
        self.host = Some(host);
    }

    /// Starts `task`
    ///
    /// # Errors
    ///
    /// No host to run it on yet
    pub fn start(&mut self, task: Task) -> Result<(), String> {
        let host = self.host.as_mut().ok_or_else(|| {
            "no host to run it on (the page's decoding workers, the application's threads)".to_owned()
        })?;

        host.start(task);

        Ok(())
    }

    /// Task `id` is no longer wanted: not run if not yet, its result dropped
    pub fn cancel(&mut self, id: u32) {
        if let Some(host) = &mut self.host {
            host.cancel(id);
        }
        self.finished.remove(&id);
    }

    /// Task `id` finished, its result handed over by a call of the page's own (the placed things')
    pub fn arrived(&mut self, id: u32, output: Output) {
        self.finished.insert(id, output);
    }

    /// What task `id` gave, once it finished
    pub fn take(&mut self, id: u32) -> Option<Output> {
        if let Some(host) = &mut self.host {
            self.finished.extend(host.finished());
        }

        self.finished.remove(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A host that runs nothing: the tasks it was given, and those cancelled
    #[derive(Clone, Default)]
    struct Held(Rc<RefCell<(Vec<u32>, Vec<u32>)>>);

    impl Tasks for Held {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}

        fn start(&mut self, task: Task) {
            self.0.borrow_mut().0.push(task.id);
        }

        fn cancel(&mut self, id: u32) {
            self.0.borrow_mut().1.push(id);
        }

        fn forget(&mut self, _: u32) {}

        fn finished(&mut self) -> Vec<(u32, Output)> {
            Vec::new()
        }
    }

    fn task(id: u32) -> Task {
        Task {
            id,
            input: Box::new([]),
            affinity: None,
            priority: Priority::High,
        }
    }

    #[test]
    fn a_task_result_is_taken_once_by_its_number_unless_cancelled() {
        let held = Held::default();
        let mut tasks = HostedTasks::default();

        assert!(tasks.start(task(1)).is_err(), "no host yet");
        tasks.set_host(Box::new(held.clone()));
        tasks.start(task(1)).unwrap();
        tasks.start(task(2)).unwrap();
        tasks.arrived(1, Ok(Box::new([7])));
        tasks.arrived(2, Err("HTTP 500".to_owned()));
        tasks.cancel(2);

        assert_eq!(tasks.take(1), Some(Ok(Box::from([7]))));
        assert!(tasks.take(1).is_none(), "taken once");
        assert!(tasks.take(2).is_none(), "cancelled");
        assert_eq!(*held.0.borrow(), (vec![1, 2], vec![2]));
    }
}
