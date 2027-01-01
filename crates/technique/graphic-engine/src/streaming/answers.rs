//! Technique · streaming: what the engine tells back of the requests it made, whether a content came, failed or does
//! not exist. It does not know what a content is.

use super::Streaming;
use super::source::Source;
use crate::spatial::Node;

impl<C> Streaming<C> {
    /// The content of `node` arrived, holding `bytes`. It is kept in the tree if a request still waits for it, and
    /// the content it replaces is released (`Work::released`)
    ///
    /// # Errors
    ///
    /// The content is given back, for the engine to free, when no request waits for it because it was cancelled
    /// meanwhile
    pub fn loaded(&mut self, node: u32, content: C, bytes: usize) -> Result<(), C> {
        let Some(state) = self.nodes.get_mut(node as usize) else {
            return Err(content);
        };

        if state.requested.take().is_none() {
            return Err(content);
        }

        if self.tree.content(node).is_some() {
            self.bytes -= state.bytes;
        }
        self.bytes += bytes;
        state.bytes = bytes;
        state.stale = false;
        state.failures = 0;
        state.absent = false;
        self.in_flight -= 1;
        self.throttle.limit = self.throttle.limit.saturating_add(1);
        self.changed = true;
        match self.tree.set_content(node, content) {
            Some(old) => self.work.released.push(old),
            None => self.contents += 1,
        }

        Ok(())
    }

    /// The source has nothing for `node` (a 404). It is not asked for again until the source changes (`invalidate`),
    /// nor while its node stays in the tree, from which `prune` removes the nodes long unseen. Its nearest ancestor
    /// that can load is asked for in its place, and stands in for good. An out of date content it held is let go, as
    /// it is no longer the source's
    pub fn missing(&mut self, node: u32) {
        let Some(state) = self.nodes.get_mut(node as usize) else {
            return;
        };

        if state.requested.take().is_none() {
            return;
        }

        state.absent = true;
        state.failures = 0;
        self.some_absent = true;
        self.in_flight -= 1;
        self.changed = true;
        self.unanswered = true;
        if self.nodes[node as usize].stale {
            self.nodes[node as usize].stale = false;
            if let Some(content) = self.take(node) {
                self.release(node, content);
            }
        }
    }

    /// The content of `node` gave its children, none if it has none. It is the case of an external tileset, of a
    /// subtree or of a hierarchy page (`CHILDREN_IN_CONTENT`). They join the tree, each weighed by `source`
    /// (`Source::weight`). The node has nothing to draw of its own, and is gone through from now on. The call is
    /// ignored when no request waits for it, because it was cancelled meanwhile
    pub fn children_loaded<S: Source>(&mut self, node: u32, source: &S, children: &[Node]) {
        let Some(state) = self.nodes.get_mut(node as usize) else {
            return;
        };

        if state.requested.take().is_none() {
            return;
        }

        state.failures = 0;
        state.forgotten = false;
        self.in_flight -= 1;
        self.throttle.limit = self.throttle.limit.saturating_add(1);
        self.changed = true;

        let had_children = !self.tree.children(node).is_empty();

        self.tree.add_children_from_content(node, children);
        self.weigh_children(source, node);
        if !had_children && !children.is_empty() {
            self.read_from_content.push(node);
        }
    }

    /// Sets the weight of the content of `node`, such as its splats or its points. It counts against
    /// `Policy::max_weight` from the next traversal, and is told before the content is `loaded`
    pub fn weigh(&mut self, node: u32, weight: usize) {
        if let Some(state) = self.nodes.get_mut(node as usize) {
            state.weight = weight;
        }
    }

    /// The content of `node` failed to load at `now` (ms). It is asked for again after a pause, doubled at each
    /// failure in a row from `RETRY_FIRST_MS` to `RETRY_MAX_MS`. Its loaded ancestor stands in meanwhile
    pub fn failed(&mut self, node: u32, now: f64) {
        let Some(state) = self.nodes.get_mut(node as usize) else {
            return;
        };

        if state.requested.take().is_none() {
            return;
        }

        state.pause(now);
        self.in_flight -= 1;
        self.changed = true;
        self.unanswered = true;
    }

    /// The content `node` holds could not be brought up to date at `now` (ms). It is out of date, and stays drawn
    /// until the one asked for after a pause (that of `failed`) is there. Nothing happens without a content, nor
    /// while a request is in flight, whose content will replace it anyway
    pub fn update_failed(&mut self, node: u32, now: f64) {
        if self.tree.content(node).is_none() || self.awaits(node) {
            return;
        }

        let state = &mut self.nodes[node as usize];

        state.stale = true;
        state.pause(now);
        self.changed = true;
        self.unanswered = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spatial::{CHILDREN_IN_CONTENT, HAS_CONTENT};
    use crate::streaming::fixtures::{Quadtree, Wants, asked, load_all, quad, streaming, tile, tiles};
    use crate::streaming::{Motion, RETRY_FIRST_MS};

    #[test]
    fn a_content_not_brought_up_to_date_stays_drawn_until_the_one_asked_after_a_pause() {
        let mut s = streaming();
        let source = Quadtree { deepest: 2 };
        let view = Wants(vec![(1, 1, 1)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let node = s.take_work().load[0].node;

        s.loaded(node, (), 1).expect("awaited");
        s.update(&source, &view, Motion::STILL, 50.0);
        s.update_failed(node, 100.0);
        s.update(&source, &view, Motion::STILL, 101.0);
        assert_eq!(s.take_work().load, []);
        assert_eq!(s.drawn(), [node]);
        s.update(&source, &view, Motion::STILL, 100.0 + RETRY_FIRST_MS);
        assert_eq!(s.take_work().load.len(), 1);
        assert_eq!(s.drawn(), [node]);
    }

    #[test]
    fn a_tile_out_of_date_found_missing_lets_go_of_its_content() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(2, 1, 1)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let node = load_all(&mut s, 1)[0];

        s.update(&source, &view, Motion::STILL, 0.5);
        s.invalidate();
        s.update(&source, &view, Motion::STILL, 1.0);
        assert_eq!(s.take_work().load.len(), 1);
        // The new source has nothing there: the former content is not its own
        s.missing(node);

        let work = s.take_work();

        assert_eq!((work.unload, work.released.len()), (vec![node], 1));
        assert!(!s.holds(node));
    }

    /// A tileset whose root's content is its children (an external tileset, `CHILDREN_IN_CONTENT`)
    struct Tileset;

    impl Source for Tileset {
        fn roots(&self, out: &mut Vec<Node>) {
            out.push(Node {
                flags: HAS_CONTENT | CHILDREN_IN_CONTENT,
                ..quad(0, 0, 0)
            });
        }

        fn children(&self, _: u64, _: &mut Vec<Node>) {
            unreachable!("its children come with its content");
        }
    }

    #[test]
    fn children_read_from_a_content_join_the_tree_once_it_is_loaded() {
        let mut s = streaming();
        let view = Wants(vec![(1, 0, 0)]);

        s.update(&Tileset, &view, Motion::ARRIVED, 0.0);

        let load = s.take_work().load;

        assert_eq!(load.iter().map(|l| tile(l.key)).collect::<Vec<_>>(), [(0, 0, 0)]);
        s.children_loaded(load[0].node, &Tileset, &[quad(1, 0, 0), quad(1, 1, 0)]);
        assert_eq!(s.in_flight(), 0);

        // Gone through from now on, its children asked as any node
        s.update(&Tileset, &view, Motion::STILL, 1.0);
        assert_eq!(tiles(&s, s.wanted()), [(1, 0, 0)]);
        assert_eq!(asked(&mut s), [(1, 0, 0)]);
    }
}
