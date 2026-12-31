//! Technique · streaming: the contents and the nodes let go, past the budgets, when the source changes, or once out
//! of view for long. It does not free the contents, which the engine does (`Work::released`).

use super::Streaming;
use super::node_state::NodeState;
use super::source::Source;
use crate::spatial::{CHILDREN_IN_CONTENT, CHILDREN_UNKNOWN};

/// Traversals between two prunings of the tree (each a pass over all its nodes)
pub(super) const PRUNE_EVERY: u64 = 30;

/// Traversals a node may go unvisited before its children are removed from the tree, when nothing is loaded or asked
/// for under them. It is two seconds at 60 frames a second, so that the tree of a long flight does not grow without
/// end
pub const PRUNE_AFTER_TRAVERSALS: u64 = 120;

/// Nodes read from contents that a source may hold before those out of view for `PRUNE_AFTER_TRAVERSALS` are let go,
/// the least recently seen first. Under it they stay, and a view coming back downloads nothing again.
///
/// A 3D Tiles tile takes about 400 bytes in its source besides its URLs, and about 300 in the tree. 65,536 of them are
/// some 50 MB, and more than any view shows. The value remains a choice. cesium-native clears the children of an
/// external tileset as it unloads it, once its cache is over its budget (`TilesetContentManager::unloadTileContent`,
/// 0.45.0)
pub const KEPT_READ_NODES: usize = 1 << 16;

/// Among the nodes whose children could be let go, one in this many is at a pruning. A pruning thus frees little at
/// once, and the more there is to free, the more it frees
const FORGOTTEN_SHARE: usize = 8;

/// Nodes whose children are let go at a pruning at least, when that many could be
const FORGOTTEN_AT_LEAST: usize = 16;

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
    /// its leaves up, one level at each call. The children read from a content are let go only past
    /// `kept_read_nodes` (`forget_read`)
    pub(super) fn prune<S: Source>(&mut self, source: &S) {
        let Some(oldest) = self.traversals.checked_sub(PRUNE_AFTER_TRAVERSALS) else {
            return;
        };

        for node in 0..self.tree.len() as u32 {
            if self.tree.is_live(node)
                && self.nodes[node as usize].visited <= oldest
                && !self.tree.has(node, CHILDREN_IN_CONTENT)
                && self.children_unused(node)
            {
                self.remove_children(node);
            }
        }

        if source.read_nodes() > self.kept_read_nodes {
            self.forget_read(source, oldest);
        }
    }

    /// Whether `node` has children, all of them leaves of the tree as it stands that hold nothing, are not asked for
    /// and are not kept
    fn children_unused(&self, node: u32) -> bool {
        let mut children = self.tree.children(node);

        !children.is_empty()
            && children.all(|child| {
                let state = &self.nodes[child as usize];

                self.tree.children(child).is_empty()
                    && self.tree.content(child).is_none()
                    && state.requested.is_none()
                    && !state.kept
                    && !state.explored
                    && !self.covers.contains(&child)
            })
    }

    /// Removes the children of `node` from the tree, and what is remembered of them
    fn remove_children(&mut self, node: u32) {
        let nodes = &mut self.nodes;

        self.tree
            .remove_children(node, &mut |removed, _| nodes[removed as usize] = NodeState::default());
    }

    /// Lets go of children read from a content, under the nodes unvisited since the traversal `oldest`, the least
    /// recently visited first. The source is told of each node (`Work::forgotten`), whose content is loaded again when
    /// a view reaches it. An external tileset inside another goes first, as the tree shrinks from its leaves up
    fn forget_read<S: Source>(&mut self, source: &S, oldest: u64) {
        let mut unused: Vec<(u64, u32)> = self
            .read_from_content
            .iter()
            .map(|&node| (self.nodes[node as usize].visited, node))
            .filter(|&(visited, node)| {
                visited <= oldest && self.children_unused(node) && source.may_forget(self.tree.key(node))
            })
            .collect();
        let count = unused.len().div_ceil(FORGOTTEN_SHARE).max(FORGOTTEN_AT_LEAST);

        if count < unused.len() {
            unused.select_nth_unstable(count);
            unused.truncate(count);
        }
        for (_, node) in unused {
            self.remove_children(node);
            self.nodes[node as usize].forgotten = true;
            self.work.forgotten.push(self.tree.key(node));
        }
        // Those whose children were removed have them unknown again
        self.read_from_content
            .retain(|&node| !self.tree.has(node, CHILDREN_UNKNOWN));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spatial::{HAS_CONTENT, Node, SpatialTree};
    use crate::streaming::fixtures::{Quadtree, Wants, node_of, streaming, tile};
    use crate::streaming::{Counts, KeyedSlots, Measure, Motion, View};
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

    /// A tileset of `TILESETS` external tilesets of `TILES` tiles each, as a source reads them: the external ones are
    /// the roots, their tiles read from their content
    struct Tilesets {
        read: KeyedSlots<Vec<u64>>,
    }

    const TILESETS: u64 = 500;
    const TILES: usize = 10;

    impl Tilesets {
        fn new() -> Self {
            let mut read = KeyedSlots::default();

            for _ in 0..TILESETS {
                read.insert(Vec::new());
            }

            Self { read }
        }

        fn read(&mut self, tileset: u64) -> Vec<Node> {
            assert!(self.read[tileset].is_empty(), "read again only once forgotten");
            self.read[tileset] = (0..TILES).map(|_| self.read.insert(Vec::new())).collect();
            self.read[tileset].iter().map(|&key| Self::node(key, 0)).collect()
        }

        fn forget(&mut self, tileset: u64) {
            for key in std::mem::take(&mut self.read[tileset]) {
                self.read.remove(key);
            }
        }

        fn node(key: u64, flags: u32) -> Node {
            Node {
                key,
                bounds: [0.0; 4],
                error: 1.0,
                flags,
            }
        }
    }

    impl Source for Tilesets {
        fn roots(&self, out: &mut Vec<Node>) {
            out.extend((0..TILESETS).map(|key| Self::node(key, HAS_CONTENT | CHILDREN_IN_CONTENT)));
        }

        fn children(&self, _: u64, _: &mut Vec<Node>) {}

        fn read_nodes(&self) -> usize {
            self.read.len()
        }
    }

    /// A view of the external tileset of this key alone, and of its tiles
    struct Sees(u64);

    impl View for Sees {
        fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
            let tileset = if tree.has(node, CHILDREN_IN_CONTENT) {
                tree.key(node)
            } else {
                tree.key(tree.parent(node))
            };

            (tileset == self.0).then_some(Measure {
                error: 0.0,
                priority: 0.0,
            })
        }
    }

    #[test]
    fn a_day_over_external_tilesets_holds_the_ones_seen_last() {
        let mut s = streaming();
        let mut source = Tilesets::new();
        let kept = TILESETS as usize + 20 * TILES;
        let (mut most_held, mut downloads, mut now) = (0, 0, 0.0);

        s.kept_read_nodes = kept;
        // Each tileset looked at for ten frames, all of them four times over
        for visit in 0..4 * TILESETS {
            let view = Sees(visit % TILESETS);

            for _ in 0..10 {
                now += 16.0;
                s.update(&source, &view, Motion::ARRIVED, now);

                let work = s.take_work();

                for key in work.forgotten {
                    source.forget(key);
                }
                for load in work.load {
                    let children = source.read(load.key);

                    downloads += 1;
                    s.children_loaded(load.node, &source, &children);
                }
            }
            assert_eq!(s.wanted().len(), TILES, "tileset {} is there", view.0);
            most_held = most_held.max(source.read.len());
        }

        // Those of the last 120 traversals stay, with what comes between two prunings
        assert!(most_held <= kept + 20 * TILES, "{most_held}");
        assert!(source.read.slots() <= kept + 20 * TILES, "{}", source.read.slots());
        assert!(s.tree().len() <= kept + 20 * TILES, "{}", s.tree().len());
        assert_eq!(downloads, 4 * TILESETS, "each one downloaded again when it is back");
    }

    /// The external tilesets under one tile that they replace, whose key is `GROUP`
    struct Grouped(Tilesets);

    const GROUP: u64 = u64::MAX;

    impl Source for Grouped {
        fn roots(&self, out: &mut Vec<Node>) {
            out.push(Tilesets::node(GROUP, 0));
        }

        fn children(&self, key: u64, out: &mut Vec<Node>) {
            if key == GROUP {
                self.0.roots(out);
            }
        }

        fn read_nodes(&self) -> usize {
            self.0.read_nodes()
        }
    }

    /// A view of the first of the tilesets of a `Grouped`
    struct SeesFirst;

    impl View for SeesFirst {
        fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
            (tree.key(node) == GROUP || Sees(0).measure(tree, node).is_some()).then_some(Measure {
                error: f64::INFINITY,
                priority: 0.0,
            })
        }
    }

    #[test]
    fn the_siblings_out_of_view_let_go_are_not_loaded_ahead_again() {
        let mut s = streaming();
        let mut source = Grouped(Tilesets::new());
        let mut downloads = 0;

        s.policy.siblings = 4;
        s.kept_read_nodes = 0;
        for frame in 0..2_000 {
            s.update(&source, &SeesFirst, Motion::ARRIVED, f64::from(frame) * 16.0);

            let work = s.take_work();

            for key in work.forgotten {
                source.0.forget(key);
            }
            for load in work.load {
                let children = source.0.read(load.key);

                downloads += 1;
                s.children_loaded(load.node, &source, &children);
            }
        }

        assert_eq!(downloads, TILESETS, "each one loaded once");
        assert_eq!(s.wanted().len(), TILES);
        assert_eq!(source.0.read.len(), TILESETS as usize + TILES);
    }

    #[test]
    fn children_read_from_a_content_stay_while_the_source_holds_few() {
        let mut s = streaming();
        let mut source = Tilesets::new();

        s.update(&source, &Sees(0), Motion::ARRIVED, 0.0);

        let load = s.take_work().load[0];
        let children = source.read(load.key);

        s.children_loaded(load.node, &source, &children);
        for frame in 1..PRUNE_AFTER_TRAVERSALS + 8 * PRUNE_EVERY {
            s.update(&source, &Sees(1), Motion::ARRIVED, frame as f64 * 16.0);
        }
        assert_eq!(s.take_work().forgotten, [0u64; 0]);
        assert_eq!(s.tree().children(load.node).len(), TILES);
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
