//! Technique · streaming: what streaming remembers of each node of the tree, such as its request, its failures and
//! the last update that drew it. It does not choose what to do with it.

use super::pace::retry_pause;

/// What streaming remembers of a node: where its content is, and when it was last wanted, drawn or waited for
#[derive(Clone, Copy, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a node's states, independent of each other, each read by its name"
)]
pub(super) struct NodeState {
    /// The bytes of its content on the GPU, while the tree holds one
    pub(super) bytes: usize,
    /// The weight of its content (`Streaming::weigh`), 0 until it is told
    pub(super) weight: usize,
    /// Its content is out of date (`Streaming::invalidate`). It is still drawn, and asked for again
    pub(super) stale: bool,
    /// When it was asked for (ms), None when no request is in flight
    pub(super) requested: Option<f64>,
    /// Failures in a row
    pub(super) failures: u32,
    /// When it may be asked for again after a failure (ms)
    pub(super) retry_at: f64,
    /// Its source has nothing there (`Streaming::missing`). It is not asked for again until the source changes
    /// (`Streaming::invalidate`), or until its node was removed from the tree (`prune`) and comes back
    pub(super) absent: bool,
    /// It is kept besides the view (`Streaming::keep`), so its content is held and it is never pruned
    pub(super) kept: bool,
    /// Its children are read for a region besides the view (`Streaming::explore`), so it is asked for and never pruned
    pub(super) explored: bool,
    /// Its children, read from its content, were let go (`Streaming::forget_read`). It is then not loaded ahead as a
    /// sibling out of view, or it would be read and let go again without end
    pub(super) forgotten: bool,
    /// Since when the view wants it (ms), None when the last traversal did not
    pub(super) wanted_since: Option<f64>,
    /// Since when it is unwanted while asked for (ms)
    pub(super) unwanted_since: Option<f64>,
    /// The last traversal split it, as an ancestor of a node it selected. The hysteresis then holds it split
    pub(super) split: bool,
    /// The last traversal that found it in view, or when a region explored last went through it
    pub(super) visited: u64,
    /// The last traversal that selected it
    pub(super) selected: u64,
    /// The last traversal that wanted its content without selecting it, because the node was refined on the way
    /// (`Policy::ask_refined`) or is a sibling out of view (`Policy::siblings`)
    pub(super) asked_besides: u64,
    /// The last update that drew it
    pub(super) drawn: u64,
    /// The last update where it was wanted but not ready
    pub(super) waiting: u64,
    /// The last update where a node drawn before inside it stood in for it
    pub(super) covered: u64,
    /// The last update where it was on the way from a node still loading down to a node standing inside it
    /// (`stand_inside`)
    pub(super) path: u64,
    /// The last update where it stood inside a node still loading
    pub(super) stands: u64,
    /// The last update where it was an ancestor of a wanted node. With `Policy::cover_levels`, its request is not cancelled
    pub(super) awaited: u64,
}

impl Default for NodeState {
    fn default() -> Self {
        Self {
            bytes: 0,
            weight: 0,
            stale: false,
            requested: None,
            failures: 0,
            retry_at: f64::NEG_INFINITY,
            absent: false,
            kept: false,
            explored: false,
            forgotten: false,
            wanted_since: None,
            unwanted_since: None,
            split: false,
            visited: 0,
            selected: 0,
            asked_besides: 0,
            drawn: 0,
            waiting: 0,
            covered: 0,
            path: 0,
            stands: 0,
            awaited: 0,
        }
    }
}

impl NodeState {
    /// Whether the traversal numbered `traversal` wanted it, or it is kept or explored
    pub(super) fn wanted_by(&self, traversal: u64) -> bool {
        self.selected == traversal || self.asked_besides == traversal || self.kept || self.explored
    }

    /// Counts a failure at `now` (ms). The node is not asked for before a pause, doubled at each failure in a row
    pub(super) fn pause(&mut self, now: f64) {
        self.retry_at = now + retry_pause(self.failures);
        self.failures += 1;
    }
}
