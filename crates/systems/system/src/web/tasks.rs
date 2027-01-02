//! `Tasks` on the web: one host for the tasks of every kind. The page gives one object (`TaskHost`: its pool of
//! workers, or the page itself without them), and each kind of task of a map gets a `WebTasks` made of that object and
//! of the task's name (`"tiles3d"`, `"pointCloud"`), which the page's worker reads to load the module that runs it.
//! The port's contract is unchanged: a `Task` carries no kind, its host does.
//!
//! In order: `start` gives the page the task and a callback (`Answers`); the page runs the task in a worker and calls
//! that callback, which puts the result in an inbox; `finished` takes what the inbox holds, as from native threads. The
//! callback touches the inbox alone: the page may call it at any time, whatever the engine is doing.
//!
//! A host whose results come back another way (an IFC file answers several times) is made without that callback
//! (`WebTasks::new`): the page then hands each result to the module that asked, by a call of its own.

use crate::Priority;
use crate::ports::tasks::{Output, Task, Tasks};
use js_sys::Function;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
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
    /// the first the view wants) before the others; `answer` called once with its result (`Answer`), after `start`
    /// returned, unless it is cancelled first
    #[wasm_bindgen(method)]
    fn start(
        this: &TaskHost,
        task: &str,
        id: u32,
        input: &[u8],
        affinity: Option<u64>,
        urgent: bool,
        answer: Option<&Function>,
    );

    /// Task `id` is no longer wanted: aborted, nothing given back
    #[wasm_bindgen(method)]
    fn cancel(this: &TaskHost, task: &str, id: u32);

    /// The result of task `id` was let go: what a worker kept for it goes too
    #[wasm_bindgen(method)]
    fn forget(this: &TaskHost, task: &str, id: u32);
}

/// What the page calls with a task's result: its number, its words (none when it failed), what its worker prepared
/// beside them, why it failed
type Answer = dyn Fn(u32, Option<Box<[u64]>>, JsValue, Option<String>);

/// The results the page gave through the callback, and the callback
struct Answers {
    callback: Closure<Answer>,
    inbox: Rc<RefCell<Inbox>>,
}

/// The tasks the page runs, and the results it gave that were not taken yet
#[derive(Default)]
struct Inbox {
    running: HashSet<u32>,
    finished: Vec<(u32, Output)>,
}

impl Inbox {
    /// The result of task `id`; false when the task is no longer wanted, its result let go
    fn arrived(&mut self, id: u32, output: Output) -> bool {
        let wanted = self.running.remove(&id);

        if wanted {
            self.finished.push((id, output));
        }

        wanted
    }

    /// Task `id` is no longer wanted, running or finished
    fn cancel(&mut self, id: u32) {
        if !self.running.remove(&id) {
            self.finished.retain(|&(finished, _)| finished != id);
        }
    }
}

/// The tasks of one name on the page's task host
pub struct WebTasks {
    host: TaskHost,
    task: &'static str,
    /// None: the page hands the results over by calls of its own
    answers: Option<Answers>,
}

impl WebTasks {
    /// The tasks named `task` (the page's worker runs them by that name) on `host`, whose results the page hands over by
    /// calls of its own
    #[must_use]
    pub const fn new(host: TaskHost, task: &'static str) -> Self {
        Self {
            host,
            task,
            answers: None,
        }
    }

    /// The tasks named `task` on `host`, their results taken from `finished`. `arrived` is called as soon as a result
    /// can be taken, with the task's number and what its worker prepared beside the words (`undefined`: nothing): to
    /// keep that, and to ask for the frame that takes the result
    pub fn answered(host: TaskHost, task: &'static str, arrived: impl Fn(u32, &JsValue) + 'static) -> Self {
        let inbox = Rc::<RefCell<Inbox>>::default();
        let filled = inbox.clone();
        let callback = Closure::<Answer>::new(move |id, words: Option<Box<[u64]>>, attached, error: Option<String>| {
            let output = words.ok_or_else(|| error.unwrap_or_else(|| "the task gave no result".to_owned()));
            // The inbox is free again before `arrived`, which may take the result at once
            let wanted = filled.borrow_mut().arrived(id, output);

            if wanted {
                arrived(id, &attached);
            }
        });

        Self {
            host,
            task,
            answers: Some(Answers { callback, inbox }),
        }
    }
}

impl Tasks for WebTasks {
    fn broadcast(&mut self, version: u32, state: &[u8]) {
        self.host.broadcast(self.task, version, state);
    }

    fn start(&mut self, task: Task) {
        let urgent = task.priority == Priority::High;
        let answer = self.answers.as_ref().map(|answers| {
            answers.inbox.borrow_mut().running.insert(task.id);

            answers.callback.as_ref().unchecked_ref::<Function>()
        });

        self.host
            .start(self.task, task.id, &task.input, task.affinity, urgent, answer);
    }

    fn cancel(&mut self, id: u32) {
        if let Some(answers) = &self.answers {
            answers.inbox.borrow_mut().cancel(id);
        }
        self.host.cancel(self.task, id);
    }

    fn forget(&mut self, id: u32) {
        self.host.forget(self.task, id);
    }

    fn finished(&mut self) -> Vec<(u32, Output)> {
        self.answers
            .as_ref()
            .map(|answers| std::mem::take(&mut answers.inbox.borrow_mut().finished))
            .unwrap_or_default()
    }
}

/// The callback goes with its tasks: those still running are cancelled first, so that the page calls nothing that is
/// gone (the engine freed: the map destroyed, the GPU lost)
impl Drop for WebTasks {
    fn drop(&mut self) {
        let Some(answers) = &self.answers else { return };
        let running = std::mem::take(&mut answers.inbox.borrow_mut().running);

        for id in running {
            self.host.cancel(self.task, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(ids: &[u32]) -> Inbox {
        Inbox {
            running: ids.iter().copied().collect(),
            finished: Vec::new(),
        }
    }

    #[test]
    fn a_running_task_s_result_is_kept_until_taken() {
        let mut inbox = started(&[1, 2]);

        assert!(inbox.arrived(1, Ok(Box::new([7]))));
        assert!(inbox.arrived(2, Err("HTTP 500".to_owned())));
        assert_eq!(
            inbox.finished,
            [(1, Ok(Box::from([7]))), (2, Err("HTTP 500".to_owned()))]
        );
        assert!(inbox.running.is_empty(), "nothing left to cancel when the host goes");
    }

    #[test]
    fn a_cancelled_task_leaves_no_result_whether_it_was_running_or_finished() {
        let mut inbox = started(&[1, 2]);

        inbox.cancel(1);
        assert!(
            !inbox.arrived(1, Ok(Box::new([7]))),
            "its answer crossed the cancellation"
        );
        assert!(inbox.arrived(2, Ok(Box::new([8]))));
        inbox.cancel(2);
        assert_eq!(inbox.finished.pop(), None);
    }
}
