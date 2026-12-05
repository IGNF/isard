//! `Tasks`: work run away from the frame's thread (the page's workers, native threads). A task is input bytes and gives
//! output bytes. A task has no kind field: one host stands for one kind of task of one layer (the vector tiles of that
//! layer), so the host knows which function to run. Tasks read a state every one of them shares (a style), sent once to
//! each worker (`broadcast`, as MapLibre sends its workers the style's layers) rather than with each task. The affinity
//! key sends the tasks of one key to the same worker, which keeps what it decoded for them (a source tile); natively it
//! is ignored. Request limits, priorities and cancellation are decided by the caller (`streaming`), not here.

use crate::Priority;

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

/// A task's result, natively (`Tasks::finished`): its output, or why it failed (a download, a malformed input). The
/// output is in 8-byte words rather than bytes so that the arrays it holds (f64 points, u32 indices) stay aligned: the
/// engine reads them in place (`Packed::read`), without copying them out, and a page's worker hands over the same
/// buffer as a `BigUint64Array`
pub type Output = Result<Box<[u64]>, String>;

/// Where tasks run
pub trait Tasks {
    /// The state the tasks share, `version` (bumped by each change), in place of the one before: the tasks started
    /// from now on read it
    fn broadcast(&mut self, version: u32, state: &[u8]);

    /// Runs `task`; its result comes back through `finished` natively, through the host's own call on the web
    fn start(&mut self, task: Task);

    /// Task `id` is no longer wanted: not run if not yet, its result dropped
    fn cancel(&mut self, id: u32);

    /// The result of task `id` was let go: what the host kept for it goes too (MapLibre's `removeTile`)
    fn forget(&mut self, id: u32);

    /// The tasks finished since the last call, by id (none on the web, whose host hands each result over itself)
    fn finished(&mut self) -> Vec<(u32, Output)>;
}
