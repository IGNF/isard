//! `Tasks` on the web: one host for the tasks of every kind. The page gives one object (`TaskHost`: its pool of
//! workers, or the page itself without them), and each kind of task of a map gets a `WebTasks` made of that object and
//! of the task's name (`"tiles3d"`, `"pointCloud"`), which the page's worker reads to load the module that runs it.
//! The port's contract is unchanged: a `Task` carries no kind, its host does. A task's result comes back through the
//! page's own call into the module that asked (the engine's `taskArrived`), not through `finished`.

use crate::Priority;
use crate::ports::tasks::{Output, Task, Tasks};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// The page's side of the tasks: its pool of workers, or the page itself without them
    #[derive(Clone)]
    pub type TaskHost;

    /// The state the tasks named `task` share, in place of the one before
    #[wasm_bindgen(method)]
    fn broadcast(this: &TaskHost, task: &str, version: u32, state: &[u8]);

    /// Runs task `id` of those named `task`; the tasks of one `affinity` on the same worker, the `urgent` ones (among
    /// the first the view wants) before the others
    #[wasm_bindgen(method)]
    fn start(this: &TaskHost, task: &str, id: u32, input: &[u8], affinity: Option<u64>, urgent: bool);

    /// Task `id` is no longer wanted: aborted, nothing given back
    #[wasm_bindgen(method)]
    fn cancel(this: &TaskHost, task: &str, id: u32);

    /// The result of task `id` was let go: what a worker kept for it goes too
    #[wasm_bindgen(method)]
    fn forget(this: &TaskHost, task: &str, id: u32);
}

/// The tasks of one name on the page's task host
pub struct WebTasks {
    host: TaskHost,
    task: &'static str,
}

impl WebTasks {
    /// The tasks named `task` (the page's worker runs them by that name) on `host`
    #[must_use]
    pub const fn new(host: TaskHost, task: &'static str) -> Self {
        Self { host, task }
    }
}

impl Tasks for WebTasks {
    fn broadcast(&mut self, version: u32, state: &[u8]) {
        self.host.broadcast(self.task, version, state);
    }

    fn start(&mut self, task: Task) {
        let urgent = task.priority == Priority::High;

        self.host.start(self.task, task.id, &task.input, task.affinity, urgent);
    }

    fn cancel(&mut self, id: u32) {
        self.host.cancel(self.task, id);
    }

    fn forget(&mut self, id: u32) {
        self.host.forget(self.task, id);
    }

    fn finished(&mut self) -> Vec<(u32, Output)> {
        Vec::new()
    }
}
