//! Technique · streaming: the nodes drawn, namely the wanted ones that are loaded and, while the others load, the
//! nodes that stand in for them. How a content fades in over what stood in is the renderer's (`renderer::pages`).

use super::Streaming;
use crate::spatial::{HAS_CONTENT, NO_NODE};

impl<C> Streaming<C> {
    /// The nodes that tile the view without overlapping. For each wanted node with a content, it is the node itself,
    /// or while it loads the nodes drawn in its place inside it. A node with neither is there itself, and its nearest
    /// ancestor drawn stands in over it
    pub fn tiling(&self) -> impl Iterator<Item = u32> + '_ {
        self.wanted
            .iter()
            .filter(|&&node| self.tree.has(node, HAS_CONTENT))
            .flat_map(|&node| {
                let first = self.inside.partition_point(|&(wanted, _)| wanted < node);
                let group = &self.inside[first..];
                let group = &group[..group.partition_point(|&(wanted, _)| wanted == node)];

                group
                    .is_empty()
                    .then_some(node)
                    .into_iter()
                    .chain(group.iter().map(|&(_, inside)| inside))
            })
    }

    /// Chooses the nodes to draw. A wanted node whose content is held is drawn. For one still loading, what stands in
    /// depends on `Policy::replacing_levels`.
    ///
    /// - Without it, as for the vector tiles, the nodes drawn before inside the node stay, so that a zoom out keeps
    ///   the finer ones until the coarser one is there. Where they do not tile the whole node, its nearest loaded
    ///   ancestor stands in too, under them, so that a zoom in keeps the coarser one and no part is left empty.
    /// - With it, as for the rasters, the nearest loaded ancestor comes first. The loaded descendants, searched that
    ///   many levels down, are drawn instead only where they tile the whole node, or where no ancestor is loaded. In
    ///   that last case the rest of the node is tiled with the nodes the tree has there (`tiling`), as in Cesium.
    ///
    /// MapLibre does for every tile as isard does without `replacing_levels`. Its `_retainLoadedChildren`
    /// (`tile_manager.ts`) keeps loaded children that cover only a part of the tile, over the loaded parent
    pub(super) fn choose_drawn(&mut self) {
        let update = self.updates;
        let before = std::mem::take(&mut self.drawn);
        let replacing = self.policy.replacing_levels > 0;
        let mut waiting = Vec::new();

        self.inside.clear();

        for i in 0..self.wanted.len() {
            let node = self.wanted[i];

            if !self.ready(node) {
                self.nodes[node as usize].waiting = update;
                waiting.push(node);
            } else if self.tree.has(node, HAS_CONTENT) {
                self.draw(node, update);
            }
            self.await_ancestors(node, update);
        }

        // The nodes drawn before inside a node still loading
        for old in before {
            if !self.tree.is_live(old) || self.tree.content(old).is_none() {
                continue;
            }

            let mut ancestor = self.tree.parent(old);

            while ancestor != NO_NODE {
                if self.nodes[ancestor as usize].waiting == update {
                    self.nodes[ancestor as usize].covered = update;
                    self.stand_inside(old, ancestor, update);
                    if !replacing {
                        self.draw(old, update);
                        self.inside.push((ancestor, old));
                    }
                    break;
                }
                ancestor = self.tree.parent(ancestor);
            }
        }

        // The loaded descendants (with `replacing_levels`), then the nearest loaded ancestor, of the nodes still
        // loading
        let mut found = Vec::new();
        let mut pieces = Vec::new();

        for node in waiting {
            let covered = self.nodes[node as usize].covered == update;

            found.clear();
            self.loaded_descendants(node, self.policy.replacing_levels, &mut found);
            for &descendant in &found {
                self.stand_inside(descendant, node, update);
            }

            let mut ancestor = self.tree.parent(node);

            while ancestor != NO_NODE
                && (!self.tree.has(ancestor, HAS_CONTENT) || self.tree.content(ancestor).is_none())
            {
                ancestor = self.tree.parent(ancestor);
            }

            pieces.clear();
            let whole = (covered || !found.is_empty()) && self.tile_inside(node, node, update, &mut pieces);

            if ancestor != NO_NODE && !whole {
                self.draw(ancestor, update);
                continue;
            }
            // The nodes drawn before are already drawn, and in its place (above)
            if !replacing {
                continue;
            }
            for &(piece, stands) in &pieces {
                if stands {
                    self.draw(piece, update);
                }
                self.inside.push((node, piece));
            }
        }
        // Sorted by the node they stand in for. The sort is stable, so those of a node keep the order they are drawn in
        self.inside.sort_by_key(|&(node, _)| node);
    }

    /// Marks the ancestors of `node`, a wanted one, as awaited. With `Policy::cover_levels`, their requests in flight
    /// are not cancelled
    fn await_ancestors(&mut self, node: u32, update: u64) {
        let mut ancestor = self.tree.parent(node);

        while ancestor != NO_NODE && self.nodes[ancestor as usize].awaited != update {
            self.nodes[ancestor as usize].awaited = update;
            ancestor = self.tree.parent(ancestor);
        }
    }

    /// Marks `descendant` as standing inside `waiting`, a node still loading, and the nodes on the way between them
    fn stand_inside(&mut self, descendant: u32, waiting: u32, update: u64) {
        let mut node = descendant;

        self.nodes[descendant as usize].stands = update;
        while node != waiting {
            node = self.tree.parent(node);
            if node == NO_NODE || self.nodes[node as usize].path == update {
                return;
            }
            self.nodes[node as usize].path = update;
        }
    }

    /// Tiles `node`, inside `waiting` still loading, with the nodes standing inside it (`stand_inside`) and, where
    /// none is, with the node the tree has there. Each goes into `pieces` with whether it stands in. Returns whether
    /// those standing in tile `node` whole
    fn tile_inside(&self, waiting: u32, node: u32, update: u64, pieces: &mut Vec<(u32, bool)>) -> bool {
        let state = &self.nodes[node as usize];

        if node != waiting && state.stands == update {
            pieces.push((node, true));

            return true;
        }
        if state.path != update {
            pieces.push((node, false));

            return false;
        }

        let mut whole = true;

        for child in self.tree.children(node) {
            whole &= self.tile_inside(waiting, child, update, pieces);
        }

        whole
    }

    /// Adds to `out` the descendants of `node` that hold their content, `levels` deep at most. In each branch, only
    /// the shallowest is taken
    fn loaded_descendants(&self, node: u32, levels: u32, out: &mut Vec<u32>) {
        if levels == 0 {
            return;
        }

        for child in self.tree.children(node) {
            if self.tree.content(child).is_some() {
                out.push(child);
            } else {
                self.loaded_descendants(child, levels - 1, out);
            }
        }
    }

    /// Draws `node` in update `update`, once
    fn draw(&mut self, node: u32, update: u64) {
        let state = &mut self.nodes[node as usize];

        if state.drawn != update {
            state.drawn = update;
            self.drawn.push(node);
        }
    }

    /// Whether `node` can be drawn as it is, because its content is held or because it has none to load
    fn ready(&self, node: u32) -> bool {
        !self.tree.has(node, HAS_CONTENT) || self.tree.content(node).is_some()
    }
}

#[cfg(test)]
mod tests {
    use crate::streaming::fixtures::{Quadtree, Wants, load_all, node_of, streaming, tiles};
    use crate::streaming::{Motion, REPLACING_LEVELS};

    #[test]
    fn a_tile_loading_shows_its_ancestor_or_the_tiles_drawn_inside_it_until_it_is_there() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };

        // Zoom in: the parent stands in until its children are there
        s.update(&source, &Wants(vec![(1, 0, 0)]), Motion::ARRIVED, 0.0);

        let parent = s.take_work().load[0].node;

        assert!(s.loaded(parent, (), 1).is_ok());

        let children = Wants(vec![(2, 0, 0), (2, 1, 0), (2, 0, 1), (2, 1, 1)]);

        s.update(&source, &children, Motion::ARRIVED, 1.0);
        assert_eq!(tiles(&s, s.drawn()), [(1, 0, 0)]);

        let loads = s.take_work().load;

        assert!(s.loaded(loads[0].node, (), 1).is_ok());
        s.update(&source, &children, Motion::STILL, 2.0);
        // One child there, the parent for the others
        assert_eq!(tiles(&s, s.drawn()), [(2, 0, 0), (1, 0, 0)]);
        for load in &loads[1..] {
            assert!(s.loaded(load.node, (), 1).is_ok());
        }
        s.update(&source, &children, Motion::STILL, 3.0);
        assert_eq!(tiles(&s, s.drawn()), children.0);

        // Zoom out again: the parent, kept, shown at once
        s.update(&source, &Wants(vec![(1, 0, 0)]), Motion::ARRIVED, 4.0);
        assert_eq!(tiles(&s, s.drawn()), [(1, 0, 0)]);
        assert_eq!(s.take_work().load, []);

        // Zoom out to a level never loaded: what is drawn inside it stays
        s.update(&source, &Wants(vec![(0, 0, 0)]), Motion::ARRIVED, 5.0);
        assert_eq!(tiles(&s, s.drawn()), [(1, 0, 0)]);
    }

    #[test]
    fn a_tile_loading_covered_in_part_by_the_tiles_drawn_before_shows_its_ancestor_in_the_rest() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };

        s.update(&source, &Wants(vec![(0, 0, 0)]), Motion::ARRIVED, 0.0);
        load_all(&mut s, 1);
        // A jump two levels down, where a single tile has arrived
        s.update(
            &source,
            &Wants(vec![(2, 0, 0), (2, 1, 0), (2, 0, 1), (2, 1, 1)]),
            Motion::ARRIVED,
            1.0,
        );
        assert!(s.loaded(node_of(&s, (2, 0, 0)), (), 1).is_ok());
        s.update(&source, &Wants(vec![(2, 0, 0), (2, 1, 0)]), Motion::ARRIVED, 2.0);
        assert_eq!(tiles(&s, s.drawn()), [(2, 0, 0), (0, 0, 0)]);

        // Back to the level between, never loaded: the tile over its quarter, the root for the three others
        s.update(&source, &Wants(vec![(1, 0, 0)]), Motion::ARRIVED, 3.0);
        assert_eq!(tiles(&s, s.drawn()), [(2, 0, 0), (0, 0, 0)]);
    }

    #[test]
    fn the_loaded_descendants_of_a_tile_still_loading_stand_in_for_it() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.policy.replacing_levels = REPLACING_LEVELS;
        // Two grandchildren loaded, then kept off the view
        s.update(&source, &Wants(vec![(4, 0, 0), (4, 3, 3)]), Motion::ARRIVED, 0.0);
        load_all(&mut s, 1);
        s.update(&source, &Wants(vec![(5, 31, 31)]), Motion::ARRIVED, 1.0);
        let _asked = s.take_work();

        // Their grandparent wanted: they stand in rather than nothing
        s.update(&source, &Wants(vec![(2, 0, 0)]), Motion::ARRIVED, 2.0);
        assert_eq!(tiles(&s, s.drawn()), [(4, 0, 0), (4, 3, 3)]);
    }

    #[test]
    fn without_replacing_levels_the_loaded_descendants_of_a_tile_still_loading_do_not_stand_in() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.update(&source, &Wants(vec![(4, 0, 0), (4, 3, 3)]), Motion::ARRIVED, 0.0);
        load_all(&mut s, 1);
        s.update(&source, &Wants(vec![(5, 31, 31)]), Motion::ARRIVED, 1.0);
        let _asked = s.take_work();

        // Their grandparent wanted: nothing stands in, as for the vector tiles
        s.update(&source, &Wants(vec![(2, 0, 0)]), Motion::ARRIVED, 2.0);
        assert_eq!(tiles(&s, s.drawn()), []);
    }

    #[test]
    fn the_tiling_puts_the_tiles_drawn_inside_a_tile_loading_in_its_place() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.policy.replacing_levels = REPLACING_LEVELS;
        s.update(&source, &Wants(vec![(4, 0, 0), (4, 3, 3)]), Motion::ARRIVED, 0.0);
        load_all(&mut s, 1);
        s.update(&source, &Wants(vec![(5, 31, 31)]), Motion::ARRIVED, 1.0);
        let _asked = s.take_work();

        // Their grandparent loading, its neighbour too: the grandchildren in the place of the one, the rest of it tiled
        // by the tiles there (their ancestor stands in), the other itself
        s.update(&source, &Wants(vec![(2, 0, 0), (2, 1, 0)]), Motion::ARRIVED, 2.0);
        assert_eq!(
            tiles(&s, &s.tiling().collect::<Vec<_>>()),
            [
                (4, 0, 0),
                (4, 1, 0),
                (4, 0, 1),
                (4, 1, 1),
                (3, 1, 0),
                (3, 0, 1),
                (4, 2, 2),
                (4, 3, 2),
                (4, 2, 3),
                (4, 3, 3),
                (2, 1, 0)
            ]
        );
    }

    #[test]
    fn the_loaded_ancestor_stands_in_unless_the_loaded_descendants_tile_the_whole_tile_loading() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.policy.replacing_levels = REPLACING_LEVELS;
        s.update(&source, &Wants(vec![(3, 0, 0)]), Motion::ARRIVED, 0.0);
        load_all(&mut s, 1);
        s.update(&source, &Wants(vec![(1, 0, 0)]), Motion::ARRIVED, 0.5);
        load_all(&mut s, 1);

        // Their tile between them loading: the ancestor rather than the descendant, which covers a quarter of it
        s.update(&source, &Wants(vec![(2, 0, 0)]), Motion::ARRIVED, 1.0);
        assert_eq!(tiles(&s, s.drawn()), [(1, 0, 0)]);
        assert_eq!(tiles(&s, &s.tiling().collect::<Vec<_>>()), [(2, 0, 0)]);

        // The four children loaded: they tile it whole, the ancestor no longer drawn
        s.update(
            &source,
            &Wants(vec![(3, 0, 0), (3, 1, 0), (3, 0, 1), (3, 1, 1)]),
            Motion::ARRIVED,
            2.0,
        );
        load_all(&mut s, 1);
        s.unload(node_of(&s, (2, 0, 0)));
        s.update(&source, &Wants(vec![(2, 0, 0)]), Motion::ARRIVED, 3.0);
        assert_eq!(tiles(&s, s.drawn()), [(3, 0, 0), (3, 1, 0), (3, 0, 1), (3, 1, 1)]);
    }
}
