//! Technique · streaming: the coarse nodes asked for so that something shows while the wanted ones load, or where
//! they cannot load. It does not know how they are drawn (`stand_ins`).

use super::Streaming;
use crate::spatial::{HAS_CONTENT, NO_NODE};

impl<C> Streaming<C> {
    /// Chooses the coarse nodes to ask for first. They are wanted while they are chosen, and those of the last plan
    /// that are no longer needed stop being wanted.
    ///
    /// For a wanted node that is missing, it is the nearest ancestor that can load, as MapLibre asks for the parent
    /// of a tile that failed (`_updateRetainedTiles`, `tile_manager.ts`). `Policy::cover_levels` adds the nodes
    /// waiting after a failure, and where nothing loaded covers a wanted node yet, its ancestor that many levels up
    pub(super) fn plan_covers(&mut self, now: f64) {
        for &node in &self.covers {
            let state = &mut self.nodes[node as usize];

            if !state.wanted_by(self.traversals) {
                state.wanted_since = None;
            }
        }
        self.covers.clear();
        // Without covers asked for nor a node missing, as for the vector tiles, there is nothing to search
        if self.policy.cover_levels == 0 && !self.some_absent {
            return;
        }

        for rank in 0..self.wanted.len() {
            let node = self.wanted[rank];

            if !self.tree.has(node, HAS_CONTENT) || self.tree.content(node).is_some() {
                continue;
            }

            let state = &self.nodes[node as usize];
            let failed = self.policy.cover_levels > 0 && state.retry_at > now;
            let cover = if state.absent || failed {
                self.loadable_ancestor(node, now)
            } else if self.policy.cover_levels > 0 && !self.covered(node) {
                self.ancestor_up(node, self.policy.cover_levels, now)
            } else {
                None
            };

            if let Some(cover) = cover
                && !self.covers.contains(&cover)
            {
                self.nodes[cover as usize].wanted_since.get_or_insert(now);
                self.nodes[cover as usize].unwanted_since = None;
                self.covers.push(cover);
            }
        }
    }

    /// Whether an ancestor of `node` holds its content
    pub(super) fn covered(&self, node: u32) -> bool {
        let mut ancestor = self.tree.parent(node);

        while ancestor != NO_NODE {
            if self.tree.content(ancestor).is_some() {
                return true;
            }
            ancestor = self.tree.parent(ancestor);
        }

        false
    }

    /// The ancestor of `node` `levels` up, or the highest one with a content when there are fewer. None when it is
    /// `node` itself, or when it cannot be asked for because it is missing or waits after a failure
    pub(super) fn ancestor_up(&self, node: u32, levels: u32, now: f64) -> Option<u32> {
        let mut cover = node;

        for _ in 0..levels {
            let parent = self.tree.parent(cover);

            if parent == NO_NODE || !self.tree.has(parent, HAS_CONTENT) {
                break;
            }
            cover = parent;
        }

        let state = &self.nodes[cover as usize];

        (cover != node && !state.absent && state.retry_at <= now).then_some(cover)
    }

    /// The nearest ancestor that may stand in for a missing or failed `node`. It is the first with a content that is
    /// neither missing nor waiting after a failure. None when an ancestor that holds its content comes first
    fn loadable_ancestor(&self, node: u32, now: f64) -> Option<u32> {
        let mut ancestor = self.tree.parent(node);

        while ancestor != NO_NODE && self.tree.has(ancestor, HAS_CONTENT) {
            let state = &self.nodes[ancestor as usize];

            if self.tree.content(ancestor).is_some() {
                return None;
            }
            if !state.absent && state.retry_at <= now {
                return Some(ancestor);
            }
            ancestor = self.tree.parent(ancestor);
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use crate::streaming::Motion;
    use crate::streaming::fixtures::{Quadtree, Wants, streaming, tile, tiles};
    use crate::streaming::requests::CANCEL_AFTER_MS;

    #[test]
    fn a_tile_with_nothing_there_has_its_nearest_ancestor_asked_and_standing_in_for_good() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(3, 2, 2)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let node = s.take_work().load[0].node;

        s.missing(node);
        s.update(&source, &view, Motion::STILL, 1.0);

        // Its parent asked in its place, urgent; the tile itself never again
        let asked = s.take_work().load;

        assert_eq!(asked.iter().map(|l| tile(l.key)).collect::<Vec<_>>(), [(2, 1, 1)]);
        assert!(s.loaded(asked[0].node, (), 1).is_ok());
        s.update(&source, &view, Motion::STILL, 2.0);
        assert_eq!(tiles(&s, s.drawn()), [(2, 1, 1)]);
        assert_eq!(s.take_work().load, []);
        assert_eq!(s.counts(2.0).absent, 1);

        // The source changed: asked again
        s.invalidate();
        s.update(&source, &view, Motion::STILL, 3.0);
        assert!(s.take_work().load.iter().any(|l| l.node == node));
    }

    #[test]
    fn where_nothing_covers_a_tile_its_ancestor_some_levels_up_is_asked_first() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.policy.cover_levels = 2;
        s.update(&source, &Wants(vec![(5, 4, 4), (5, 5, 4)]), Motion::ARRIVED, 0.0);

        let asked: Vec<_> = s.take_work().load.iter().map(|l| (tile(l.key), l.urgent)).collect();

        // One cover for both, first and urgent
        assert_eq!(asked, [((3, 1, 1), true), ((5, 4, 4), true), ((5, 5, 4), true)]);
    }

    #[test]
    fn a_failed_tile_has_its_nearest_ancestor_asked_while_it_waits() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants(vec![(3, 2, 2)]);

        s.policy.cover_levels = 2;
        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let loads = s.take_work().load;

        assert_eq!(
            loads.iter().map(|l| tile(l.key)).collect::<Vec<_>>(),
            [(1, 0, 0), (3, 2, 2)]
        );
        assert!(s.loaded(loads[0].node, (), 1).is_ok());
        s.failed(loads[1].node, 10.0);
        s.update(&source, &view, Motion::STILL, 11.0);
        // Its parent asked meanwhile, finer than the cover drawn
        assert_eq!(
            s.take_work().load.iter().map(|l| tile(l.key)).collect::<Vec<_>>(),
            [(2, 1, 1)]
        );
    }

    #[test]
    fn a_cover_no_longer_needed_is_cancelled() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.policy.cover_levels = 2;
        s.update(&source, &Wants(vec![(5, 4, 4)]), Motion::ARRIVED, 0.0);

        let cover = s.take_work().load[0];

        assert_eq!(tile(cover.key), (3, 1, 1));
        // Elsewhere: the former cover unwanted, cancelled after its grace
        let there = Wants(vec![(5, 28, 28)]);

        s.update(&source, &there, Motion::ARRIVED, 1.0);
        // Unwanted from the next plan on
        s.update(&source, &there, Motion::STILL, 2.0);
        assert!(!s.take_work().cancel.contains(&cover.node));
        s.update(&source, &there, Motion::STILL, 2.0 + CANCEL_AFTER_MS);
        assert!(s.take_work().cancel.contains(&cover.node));
    }
}
