//! Technique · streaming: the contents and the nodes let go, past the budgets, when the source changes, or once out
//! of view for long. It does not free the contents, which the engine does (`Work::released`).

use super::Streaming;
use super::node_state::NodeState;
use crate::spatial::CHILDREN_IN_CONTENT;

/// Traversals between two prunings of the tree (each a pass over all its nodes)
pub(super) const PRUNE_EVERY: u64 = 30;

/// Traversals a node may go unvisited before its children are removed from the tree, when nothing is loaded or asked
/// for under them. It is two seconds at 60 frames a second, so that the tree of a long flight does not grow without
/// end
pub const PRUNE_AFTER_TRAVERSALS: u64 = 120;

impl<C> Streaming<C> {
    /// Lets go of the content of `node` for the engine's own memory budget. It is asked for again when wanted
    pub fn unload(&mut self, node: u32) {
        if let Some(content) = self.take(node) {
            self.nodes[node as usize].stale = false;
            self.release(node, content);
            self.changed = true;
        }
    }

    /// Marks every content out of date, because the source changed or the tiles are to be cut again. Those drawn stay
    /// until their new content is there, and those kept without being drawn are let go. The requests in flight are
    /// cancelled and made again.
    ///
    /// What the source said of each node is forgotten, namely that it is missing, its failures and their pause. The
    /// pace of a throttled server is kept, since it is that of the server and of the link, which another source on
    /// the same server shares. It grows back by one at each content loaded
    pub fn invalidate(&mut self) {
        self.unload_kept();
        for node in 0..self.nodes.len() as u32 {
            let state = &mut self.nodes[node as usize];

            if self.tree.content(node).is_some() {
                state.stale = true;
            }
            state.absent = false;
            state.failures = 0;
            state.retry_at = f64::NEG_INFINITY;
            if state.requested.take().is_some() {
                self.in_flight -= 1;
                self.work.cancel.push(node);
            }
        }
        self.some_absent = false;
        self.changed = true;
    }

    /// Lets go of every content and cancels every request, because the same source is read again from nothing after a
    /// mask changed, or because the tree is about to be replaced. The contents are asked for again when wanted.
    ///
    /// What the source said of each node stays, namely that it is missing, its failures and their pause. The pace of
    /// a throttled server stays too, as in `invalidate`
    pub fn release_all(&mut self) {
        for node in 0..self.nodes.len() as u32 {
            let state = &mut self.nodes[node as usize];

            state.stale = false;
            if state.requested.take().is_some() {
                self.work.cancel.push(node);
            }
            if let Some(content) = self.take(node) {
                self.release(node, content);
            }
        }
        self.in_flight = 0;
        self.asked.clear();
        self.drawn.clear();
        self.inside.clear();
        self.changed = true;
    }

    /// Lets go of the contents held but not drawn, because a style changed and they would come back with the old one
    pub fn unload_kept(&mut self) {
        for node in 0..self.nodes.len() as u32 {
            if self.nodes[node as usize].drawn < self.updates
                && let Some(content) = self.take(node)
            {
                self.nodes[node as usize].stale = false;
                self.release(node, content);
            }
        }
        self.changed = true;
    }

    /// Takes the content of `node` from the tree, and counts it out
    pub(super) fn take(&mut self, node: u32) -> Option<C> {
        let content = self.tree.take_content(node);

        if content.is_some() {
            self.contents -= 1;
            self.bytes -= std::mem::take(&mut self.nodes[node as usize].bytes);
        }

        content
    }

    /// Tells the engine to let go of the content of `node`, already taken from the tree
    pub(super) fn release(&mut self, node: u32, content: C) {
        self.work.unload.push(node);
        self.work.released.push(content);
    }

    /// Lets go of the least recently drawn content to make room for a request. A content drawn by this update, kept
    /// or being refreshed stays. Returns false when there is none to let go. `room` is the list of those contents,
    /// made at the first call
    pub(super) fn make_room(&mut self, room: &mut Option<Vec<(u64, u32)>>) -> bool {
        let updates = self.updates;
        let room = room.get_or_insert_with(|| {
            let mut list: Vec<(u64, u32)> = (0..self.nodes.len() as u32)
                .filter(|&node| {
                    let state = &self.nodes[node as usize];

                    state.drawn != updates
                        && !state.kept
                        && state.requested.is_none()
                        && self.tree.content(node).is_some()
                })
                .map(|node| (self.nodes[node as usize].drawn, node))
                .collect();

            list.sort_unstable_by(|a, b| b.cmp(a));
            list
        });
        let Some((_, node)) = room.pop() else {
            return false;
        };

        self.nodes[node as usize].stale = false;
        if let Some(content) = self.take(node) {
            self.release(node, content);
        }

        true
    }

    /// Lets go of the contents held but not drawn past `kept_bytes`, the least recently drawn first. Those kept
    /// besides the view stay
    pub(super) fn keep_to_budget(&mut self) {
        let mut kept: Vec<(u64, usize, u32)> = Vec::new();

        for (node, state) in self.nodes.iter().enumerate() {
            if state.drawn != self.updates && !state.kept && self.tree.content(node as u32).is_some() {
                kept.push((state.drawn, state.bytes, node as u32));
            }
        }

        let mut held: usize = kept.iter().map(|&(_, bytes, _)| bytes).sum();

        if held <= self.kept_bytes {
            return;
        }

        kept.sort_unstable();
        for (_, bytes, node) in kept {
            if held <= self.kept_bytes {
                break;
            }

            held -= bytes;
            self.nodes[node as usize].stale = false;
            if let Some(content) = self.take(node) {
                self.release(node, content);
            }
        }
    }

    /// Removes from the tree the children of the nodes unvisited for `PRUNE_AFTER_TRAVERSALS`, where those children
    /// are leaves of the tree as it stands, hold nothing, are not asked for and are not kept. The tree shrinks from
    /// its leaves up, one level at each call
    pub(super) fn prune(&mut self) {
        let Some(oldest) = self.traversals.checked_sub(PRUNE_AFTER_TRAVERSALS) else {
            return;
        };

        for node in 0..self.tree.len() as u32 {
            // Children read from a content stay, since they would have to be downloaded again
            if !self.tree.is_live(node)
                || self.nodes[node as usize].visited > oldest
                || self.tree.has(node, CHILDREN_IN_CONTENT)
            {
                continue;
            }

            let children = self.tree.children(node);
            let empty = !children.is_empty()
                && children.clone().all(|child| {
                    let state = &self.nodes[child as usize];

                    self.tree.children(child).is_empty()
                        && self.tree.content(child).is_none()
                        && state.requested.is_none()
                        && !state.kept
                        && !state.explored
                        && !self.covers.contains(&child)
                });

            if empty {
                let nodes = &mut self.nodes;

                self.tree
                    .remove_children(node, &mut |removed, _| nodes[removed as usize] = NodeState::default());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spatial::CHILDREN_UNKNOWN;
    use crate::streaming::fixtures::{Quadtree, Wants, node_of, streaming, tile};
    use crate::streaming::{Counts, Motion};
    use glam::DVec3;

    #[test]
    fn a_content_is_held_by_the_tree_and_comes_back_to_be_freed_once_let_go() {
        let mut s = Streaming::<&str>::new(DVec3::ZERO, 1.0, usize::MAX);
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(2, 1, 1)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let node = s.take_work().load[0].node;

        assert_eq!(s.loaded(node, "first", 10), Ok(()));
        assert_eq!(s.content(node), Some(&"first"));
        s.update(&source, &view, Motion::STILL, 0.5);
        assert_eq!(s.drawn(), [node]);

        // Cut again: the new content replaces the old one, released
        s.invalidate();
        s.update(&source, &view, Motion::STILL, 1.0);
        assert_eq!(s.take_work().load.len(), 1);
        assert_eq!(s.loaded(node, "second", 10), Ok(()));
        assert_eq!(s.take_work().released, ["first"]);

        // The engine's memory budget lets it go: the node told to the source, the content given back
        s.unload(node);
        let work = s.take_work();

        assert_eq!((work.unload, work.released), (vec![node], vec!["second"]));
        assert!(!s.holds(node));
    }

    #[test]
    fn contents_kept_out_of_view_are_let_go_past_the_budget_least_recently_drawn_first() {
        let mut s = Streaming::<()>::new(DVec3::ZERO, 1.0, 25);
        let source = Quadtree { deepest: 3 };
        // Each tile loaded in turn, what was let go meanwhile
        let load = |s: &mut Streaming<()>, wanted: (u32, u32, u32), now: f64| {
            s.update(&source, &Wants(vec![wanted]), Motion::ARRIVED, now);

            let work = s.take_work();

            for l in work.load {
                assert!(s.loaded(l.node, (), 10).is_ok());
            }
            s.update(&source, &Wants(vec![wanted]), Motion::STILL, now);

            [work.unload, s.take_work().unload].concat()
        };

        assert_eq!(load(&mut s, (3, 0, 0), 0.0), [0u32; 0]);
        assert_eq!(load(&mut s, (3, 7, 7), 1.0), [0u32; 0]);
        // 20 bytes kept, under the budget
        assert_eq!(load(&mut s, (3, 0, 7), 2.0), [0u32; 0]);

        let oldest = node_of(&s, (3, 0, 0));

        assert_eq!(load(&mut s, (3, 7, 0), 3.0), [oldest]);
        assert!(!s.holds(oldest));
    }

    #[test]
    fn the_branches_out_of_view_long_enough_are_pruned_from_their_leaves_up() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.update(&source, &Wants(vec![(6, 0, 0)]), Motion::ARRIVED, 0.0);
        let _asked = s.take_work();

        let grown = s.tree().live();

        for frame in 0..PRUNE_AFTER_TRAVERSALS + 8 * PRUNE_EVERY {
            s.update(&source, &Wants(vec![(1, 1, 1)]), Motion::ARRIVED, frame as f64 * 16.0);
        }

        // The far tile's request cancelled, its branch gone but for the first level
        assert!(s.tree().live() < grown);
        assert_eq!(s.tree().live(), 5);

        let first = node_of(&s, (1, 0, 0));

        assert!(s.tree().children(first).is_empty() && s.tree().has(first, CHILDREN_UNKNOWN));
    }

    #[test]
    fn a_source_changed_forgets_the_pause_after_a_failure() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(2, 1, 1)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let node = s.take_work().load[0].node;

        s.failed(node, 10.0);
        assert_eq!(s.counts(11.0).backing_off, 1);
        s.invalidate();
        assert_eq!(s.counts(11.0).backing_off, 0);
        s.update(&source, &view, Motion::STILL, 11.0);
        assert_eq!(s.take_work().load.iter().map(|l| l.node).collect::<Vec<_>>(), [node]);
    }

    #[test]
    fn letting_go_of_everything_keeps_what_the_source_said_is_missing() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(3, 2, 2), (3, 3, 2)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let loads = s.take_work().load;

        s.missing(loads[0].node);
        assert!(s.loaded(loads[1].node, (), 1).is_ok());
        s.update(&source, &view, Motion::STILL, 1.0);

        let parent = s.take_work().load[0].node;

        s.release_all();

        let work = s.take_work();

        // The parent's request cancelled, the tile let go
        assert_eq!((work.cancel, work.unload), (vec![parent], vec![loads[1].node]));
        assert_eq!(
            s.counts(2.0),
            Counts {
                absent: 1,
                ..Counts::default()
            }
        );
        // Asked again but for the tile missing, its parent in its place
        s.update(&source, &view, Motion::STILL, 2.0);
        assert_eq!(
            s.take_work().load.iter().map(|l| tile(l.key)).collect::<Vec<_>>(),
            [(2, 1, 1), (3, 3, 2)]
        );
    }
}
