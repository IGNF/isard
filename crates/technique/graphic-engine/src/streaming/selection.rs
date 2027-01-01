//! Technique · streaming: the traversal that selects the nodes a view wants, by their error on screen. It does not
//! choose what is drawn while they load.

use super::Streaming;
use super::source::Source;
use super::view::{Measure, View};
use crate::spatial::{CHILDREN_IN_CONTENT, CHILDREN_UNKNOWN, HAS_CONTENT, NO_NODE, REFINE_ADD};
use std::collections::BinaryHeap;

/// How much under the refinement threshold a node split by the last traversal must measure before it is whole again.
/// Its children go back to it under `max_error / HYSTERESIS`, so that a camera resting near the size where a node
/// splits does not make its level go back and forth from frame to frame.
///
/// The errors of two levels being in a ratio of 2, 1.15 is a fifth of a zoom level (log2 1.15 = 0.2). A zoom that
/// rocks by less keeps the level it has. In exchange, a zoom out keeps the finer level, up to four times the tiles, a
/// fifth of a level longer. The value remains a choice. Cesium (`canTraverse`, `Cesium3DTilesetTraversal.js`,
/// 1.148.1) and 3DTilesRendererJS (`canTraverse`, `traverseFunctions.js`, 0.5.5) compare the error to a single
/// threshold
pub const HYSTERESIS: f64 = 1.15;

/// The number of nodes past which a traversal refines no more. The nodes left are drawn as they are, so that a tilted
/// view over the horizon does not ask for ever more draws. The last node refined may bring a few more than this, and so
/// may those without a content of their own (a group of tiles, an external tileset): they draw nothing as they are.
///
/// On flat ground at the steepest default pitch (70 degrees), the raster tiles of a view are 141 at most at 1920 by
/// 1080 CSS pixels and 216 at 2560 by 1440. Only 3840 by 2160 reaches the limit, where 410 would be selected without
/// it (`crates/domain/layers/tests/streaming_constants.rs`). The value remains a choice. The nearest limit elsewhere
/// is loaders.gl's `maximumTilesSelected` (`tileset-3d.ts`, 5.0.11), which is 0 by default, for no limit, and leaves
/// out the farthest tiles rather than stop refining
pub const MAX_SELECTED: usize = 400;

/// What a traversal found (`Streaming::traverse`)
pub(super) struct Traversal {
    /// The nodes selected, with their priority
    pub(super) selected: Vec<(u32, f64)>,
    /// The nodes refined whose content is asked for (`Policy::ask_refined`), with their priority
    pub(super) refined: Vec<(u32, f64)>,
    /// The children out of view of the nodes refined, whose content is to load (`Policy::siblings`)
    pub(super) siblings: Vec<u32>,
}

impl<C> Streaming<C> {
    /// Selects the nodes `view` wants, in their order of priority, the hysteresis holding split those the last
    /// traversal split. Marks the nodes split for the next traversal, and when each selected node became wanted
    pub(super) fn select<S: Source, V: View>(&mut self, source: &S, view: &V, now: f64) {
        let Traversal {
            mut selected,
            mut refined,
            siblings,
        } = self.traverse(source, view, true);

        selected.sort_by(|a, b| a.1.total_cmp(&b.1));
        refined.sort_by(|a, b| a.1.total_cmp(&b.1));

        let before = [
            std::mem::take(&mut self.wanted),
            std::mem::take(&mut self.refined),
            std::mem::take(&mut self.siblings),
        ];

        self.wanted.extend(selected.iter().map(|&(node, _)| node));
        self.refined.extend(refined.iter().map(|&(node, _)| node));
        self.siblings = siblings;
        for &node in &self.wanted {
            self.nodes[node as usize].selected = self.traversals;
        }
        for &node in self.refined.iter().chain(&self.siblings) {
            self.nodes[node as usize].asked_besides = self.traversals;
        }
        for &node in self.wanted.iter().chain(&self.refined).chain(&self.siblings) {
            let state = &mut self.nodes[node as usize];

            state.wanted_since.get_or_insert(now);
            state.unwanted_since = None;
        }
        // Those that left the selection are no longer wanted
        for node in before.into_iter().flatten() {
            let state = &mut self.nodes[node as usize];

            if !state.wanted_by(self.traversals) {
                state.wanted_since = None;
            }
        }
        // The nodes refined on the way are asked for among the wanted ones, by priority
        self.asks.clear();
        if !refined.is_empty() {
            let (mut w, mut r) = (0, 0);

            while w < selected.len() || r < refined.len() {
                if w == selected.len() || (r < refined.len() && refined[r].1 < selected[w].1) {
                    self.asks.push(refined[r].0);
                    r += 1;
                } else {
                    self.asks.push(selected[w].0);
                    w += 1;
                }
            }
        }
        self.mark_split();
    }

    /// The nodes `view` selects, from the roots, with their priority. A node is refined while its error on screen is
    /// past `max_error` and it has children. With `hysteresis`, the limit is `max_error / self.hysteresis` for a node
    /// the last traversal split. The other nodes are selected.
    ///
    /// The children of a node are created by `source` the first time. A node whose children come with its content is
    /// always gone through once they are there. The traversal goes depth first, or takes the most wanted node first
    /// when there is a budget of weight (`Policy::max_weight`). It also finds the nodes refined whose content is
    /// asked for (`Policy::ask_refined`) and the siblings out of view (`Policy::siblings`)
    pub(super) fn traverse<S: Source, V: View>(&mut self, source: &S, view: &V, hysteresis: bool) -> Traversal {
        let mut found = Traversal {
            selected: Vec::with_capacity(self.wanted.len()),
            refined: Vec::new(),
            siblings: Vec::new(),
        };
        let mut next = Next::new(self.policy.max_weight < usize::MAX);
        let mut children = Vec::new();
        // The weight of the nodes selected so far (`Policy::max_weight`)
        let mut weight = 0usize;

        for root in self.tree.roots() {
            next.push(root, view.measure(&self.tree, root));
        }

        while let Some((node, measure)) = next.pop() {
            let Some(measure) = measure else {
                continue;
            };
            let state = &mut self.nodes[node as usize];

            state.visited = self.traversals;
            let margin = if hysteresis && state.split {
                1.0 / self.hysteresis
            } else {
                1.0
            };
            let coarse = measure.error > self.max_error * margin;
            // Its children are read from its content, and it is gone through once they are there
            let through = self.tree.has(node, CHILDREN_IN_CONTENT);

            if coarse && !through && self.tree.has(node, CHILDREN_UNKNOWN) {
                children.clear();
                source.children(self.tree.key(node), &mut children);
                self.add_children(source, node, &children);
            }

            let node_weight = self.nodes[node as usize].weight;
            let within = weight.saturating_add(node_weight) <= self.policy.max_weight;
            let adds = self.tree.has(node, REFINE_ADD);

            // Past the budget, a node adding to its parent is left out with its descendants
            if !within && adds {
                continue;
            }

            // While one of the children that replace a content is not to be asked for yet, the content stays whole in
            // place of all of them, as in Cesium
            let kept =
                coarse && !adds && !through && self.tree.has(node, HAS_CONTENT) && self.one_waits_under(node, view);
            let refine = (coarse || through) && within && !kept && !self.tree.children(node).is_empty();

            let draws = self.tree.has(node, HAS_CONTENT) && !through;

            if refine && (!draws || found.selected.len() + next.len() < MAX_SELECTED) {
                if adds {
                    // Its own content drawn with its children's
                    found.selected.push((node, measure.priority));
                    weight += node_weight;
                } else if self.policy.ask_refined && self.tree.has(node, HAS_CONTENT) && !self.holds(node) {
                    found.refined.push((node, measure.priority));
                }
                self.push_children(node, view, &mut next, &mut found.siblings);
            } else {
                found.selected.push((node, measure.priority));
                weight += node_weight;
            }
        }

        found
    }

    /// Whether one of the nodes that would replace the content of `node` waits (`View::waits`). They are its
    /// children, or those under a child that draws nothing itself, such as a group of tiles or an external tileset
    fn one_waits_under<V: View>(&self, node: u32, view: &V) -> bool {
        self.tree.children(node).any(|child| {
            let draws = self.tree.has(child, HAS_CONTENT) && !self.tree.has(child, CHILDREN_IN_CONTENT);

            view.waits(&self.tree, child) || (!draws && self.one_waits_under(child, view))
        })
    }

    /// Measures the children of `node`, which is refined, and adds those in view to the nodes to visit.
    ///
    /// A child of a node that adds to its own content is left out where that content, seen from the child, already
    /// meets the error, as Cesium and 3DTilesRendererJS do. A child out of view is a sibling (`Policy::siblings`)
    /// when its content is to load, `node` is replaced by its children, and its own were not let go
    fn push_children<V: View>(&self, node: u32, view: &V, next: &mut Next, siblings: &mut Vec<u32>) {
        let adds = self.tree.has(node, REFINE_ADD);
        // Only under a node that draws a content of its own. An external tileset does not, and its root has its error
        let drawn = adds && self.tree.has(node, HAS_CONTENT) && !self.tree.has(node, CHILDREN_IN_CONTENT);

        for child in self.tree.children(node) {
            let measure = view.measure(&self.tree, child);

            match measure {
                None if !adds
                    && self.policy.siblings > 0
                    && self.tree.has(child, HAS_CONTENT)
                    && !self.holds(child)
                    && !self.nodes[child as usize].forgotten
                    && !view.waits(&self.tree, child) =>
                {
                    siblings.push(child);
                }
                Some(seen) if drawn && self.tree.error(child) > 0.0 => {
                    let parent = f64::from(self.tree.error(node)) / f64::from(self.tree.error(child));

                    if seen.error * parent <= self.max_error {
                        continue;
                    }
                }
                _ => {}
            }
            // One out of view is not visited, so it takes no place among those drawn (`MAX_SELECTED`)
            if measure.is_some() {
                next.push(child, measure);
            }
        }
    }

    /// Marks the ancestors of the nodes wanted as split, and those the last traversal marked no longer
    fn mark_split(&mut self) {
        for &node in &self.split {
            self.nodes[node as usize].split = false;
        }

        self.split.clear();
        for &node in &self.wanted {
            let mut ancestor = self.tree.parent(node);

            // Up to an ancestor already marked, whose own ancestors are marked too
            while ancestor != NO_NODE && !self.nodes[ancestor as usize].split {
                self.nodes[ancestor as usize].split = true;
                self.split.push(ancestor);
                ancestor = self.tree.parent(ancestor);
            }
        }
    }
}

/// The nodes a traversal is yet to visit, each with its measure, None when it is out of view. They are a stack,
/// visited depth first, or a queue giving the most wanted first when a budget of weight makes the order matter
/// (`Policy::max_weight`)
enum Next {
    Stack(Vec<(u32, Option<Measure>)>),
    Queue(BinaryHeap<Queued>),
}

impl Next {
    fn new(by_priority: bool) -> Self {
        if by_priority {
            Self::Queue(BinaryHeap::new())
        } else {
            Self::Stack(Vec::new())
        }
    }

    fn push(&mut self, node: u32, measure: Option<Measure>) {
        match self {
            Self::Stack(stack) => stack.push((node, measure)),
            // Out of view, nothing to visit
            Self::Queue(queue) => {
                if let Some(measure) = measure {
                    queue.push(Queued { node, measure });
                }
            }
        }
    }

    fn pop(&mut self) -> Option<(u32, Option<Measure>)> {
        match self {
            Self::Stack(stack) => stack.pop(),
            Self::Queue(queue) => queue.pop().map(|q| (q.node, Some(q.measure))),
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Stack(stack) => stack.len(),
            Self::Queue(queue) => queue.len(),
        }
    }
}

/// A node waiting in the queue of a traversal by priority. The most wanted, of the lowest priority number, is on top
struct Queued {
    node: u32,
    measure: Measure,
}

impl Ord for Queued {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.measure.priority.total_cmp(&self.measure.priority)
    }
}

impl PartialOrd for Queued {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Queued {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Queued {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spatial::{Node, SpatialTree};
    use crate::streaming::Motion;
    use crate::streaming::fixtures::{Quadtree, Wants, asked, node_of, streaming, tile, tiles};
    use crate::streaming::requests::MAX_REQUESTS;
    use glam::DVec3;

    #[test]
    fn the_children_out_of_view_take_no_place_among_the_nodes_drawn() {
        let mut s = streaming();
        // 380 tiles, fewer than are drawn at most, in the last corner ten levels down: at each level on the way, three
        // children are out of view
        let corner = ((1 << 10) - 1) * 32;
        let wanted = (0..19).flat_map(|x| (0..20).map(move |y| (15, corner + x, corner + y)));
        let view = Wants(wanted.collect());

        s.update(&Quadtree { deepest: 15 }, &view, Motion::ARRIVED, 0.0);

        let mut found = tiles(&s, s.wanted());

        found.sort_unstable();
        assert_eq!(found, view.0);
    }

    #[test]
    fn a_split_tile_stays_split_until_it_measures_under_the_threshold_over_the_hysteresis() {
        /// Every tile measuring `error` at level 0, half as much a level down
        struct Uniform(f64);

        impl View for Uniform {
            fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
                let (z, _, _) = tile(tree.key(node));

                Some(Measure {
                    error: self.0 / f64::from(1u32 << z),
                    priority: 0.0,
                })
            }
        }

        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let mut level = |error: f64| {
            s.update(&source, &Uniform(error), Motion::ARRIVED, 0.0);
            tile(s.tree().key(s.wanted()[0])).0
        };

        assert_eq!(level(1.05), 1);
        // Back under the threshold, not under it over the hysteresis: still split
        assert_eq!(level(0.95), 1);
        assert_eq!(level(0.85), 0);
        // Not split again under the threshold
        assert_eq!(level(0.95), 0);

        // Without hysteresis (the 3D Tiles'), whole again as soon as it is under the threshold
        s.hysteresis = 1.0;
        let mut level = |error: f64| {
            s.update(&source, &Uniform(error), Motion::ARRIVED, 0.0);
            tile(s.tree().key(s.wanted()[0])).0
        };

        assert_eq!(level(1.05), 1);
        assert_eq!(level(0.95), 0);
    }

    #[test]
    fn a_zoom_rocking_by_less_than_a_fifth_of_a_level_keeps_the_level_it_has() {
        /// The root alone measured, its children fine enough
        struct Rocking(f64);

        impl View for Rocking {
            fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
                let root = tile(tree.key(node)).0 == 0;

                Some(Measure {
                    error: if root { self.0 } else { 0.0 },
                    priority: 0.0,
                })
            }
        }

        // The changes of level over 20 frames of a zoom going from one side of the threshold to the other, `width` levels
        // apart, the larger side first
        let changes = |hysteresis: f64, width: f64| {
            let mut s = streaming();
            let mut counts = Vec::new();

            s.hysteresis = hysteresis;
            for frame in 0..20 {
                let zoom = if frame % 2 == 0 { 0.01 } else { 0.01 - width };

                s.update(&Quadtree { deepest: 4 }, &Rocking(zoom.exp2()), Motion::ARRIVED, 0.0);
                counts.push(s.wanted().len());
            }

            counts.windows(2).filter(|pair| pair[0] != pair[1]).count()
        };

        assert_eq!(changes(1.0, 0.2), 19);
        assert_eq!(changes(HYSTERESIS, 0.2), 0);
        assert_eq!(changes(HYSTERESIS, 0.22), 19);
    }

    #[test]
    fn past_the_most_nodes_drawn_those_that_draw_nothing_themselves_are_still_gone_through() {
        /// Tiles whose level 5 only groups those under it
        struct Groups(Quadtree);

        impl Source for Groups {
            fn roots(&self, out: &mut Vec<Node>) {
                self.0.roots(out);
            }

            fn children(&self, key: u64, out: &mut Vec<Node>) {
                self.0.children(key, out);
                for node in out.iter_mut().filter(|node| tile(node.key).0 == 5) {
                    node.flags &= !HAS_CONTENT;
                }
            }
        }

        /// Every tile to refine as far as it can
        struct Near;

        impl View for Near {
            fn measure<C>(&self, _: &SpatialTree<C>, _: u32) -> Option<Measure> {
                Some(Measure {
                    error: 100.0,
                    priority: 0.0,
                })
            }
        }

        let mut s = streaming();

        s.update(&Groups(Quadtree { deepest: 7 }), &Near, Motion::ARRIVED, 0.0);
        assert!(s.wanted().len() >= MAX_SELECTED);
        assert!(s.wanted().iter().all(|&node| s.tree().has(node, HAS_CONTENT)));
    }

    /// An octree of cubes `2^(1 - level)` wide round the origin, each refined by adding to it, as a point cloud's
    struct Octree {
        deepest: u32,
    }

    fn cube(level: u32, [x, y, z]: [u32; 3]) -> Node {
        let size = 2f32.powi(1 - level as i32);
        let center = [x, y, z].map(|c| -1.0 + (c as f32 + 0.5) * size);

        Node {
            key: (u64::from(level) << 60) | (u64::from(x) << 40) | (u64::from(y) << 20) | u64::from(z),
            bounds: [center[0], center[1], center[2], size * 0.866],
            error: size / 16.0,
            flags: HAS_CONTENT | REFINE_ADD,
        }
    }

    impl Source for Octree {
        fn roots(&self, out: &mut Vec<Node>) {
            out.push(cube(0, [0, 0, 0]));
        }

        fn children(&self, key: u64, out: &mut Vec<Node>) {
            let level = (key >> 60) as u32;
            let [x, y, z] = [(key >> 40) & 0xf_ffff, (key >> 20) & 0xf_ffff, key & 0xf_ffff].map(|c| c as u32);

            if level < self.deepest {
                for i in 0..8 {
                    out.push(cube(
                        level + 1,
                        [2 * x + (i & 1), 2 * y + ((i >> 1) & 1), 2 * z + (i >> 2)],
                    ));
                }
            }
        }
    }

    /// An eye above the cube: the spheres above it are out of view; the error on screen is the geometric error over
    /// the distance, times `pixels` (the screen's height over the field of view)
    struct Eye {
        at: DVec3,
        pixels: f64,
    }

    impl View for Eye {
        fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
            let [x, y, z, radius] = tree.bounds(node).map(f64::from);
            let center = tree.origin + DVec3::new(x, y, z);

            if center.z - radius > self.at.z {
                return None;
            }

            let distance = (center.distance(self.at) - radius).max(1e-6);

            Some(Measure {
                error: f64::from(tree.error(node)) * self.pixels / distance,
                priority: distance,
            })
        }
    }

    #[test]
    fn the_same_traversal_streams_an_octree_refined_by_adding() {
        let mut s = streaming();
        let source = Octree { deepest: 5 };
        let eye = Eye {
            at: DVec3::new(0.0, 0.0, 0.6),
            pixels: 64.0,
        };

        s.update(&source, &eye, Motion::ARRIVED, 0.0);

        let asked = s.take_work().load.len();
        let wanted = s.wanted().to_vec();
        let level = |node: u32| s.tree().key(node) >> 60;
        let deepest = wanted.iter().map(|&n| level(n)).max().unwrap_or(0);

        // The root wanted with its children (added to, not replaced), finer near the eye, none above it
        assert!(wanted.contains(&0));
        assert!(deepest >= 3, "{deepest}");
        assert!(
            wanted
                .iter()
                .all(|&n| s.tree().bounds(n)[2] - s.tree().bounds(n)[3] <= 0.6)
        );
        assert_eq!(asked, wanted.len().min(MAX_REQUESTS));
        // The finest under the eye only: a cube of the first level away from it is not refined
        let far = s
            .tree()
            .children(0)
            .find(|&c| s.tree().bounds(c)[0] > 0.0 && s.tree().bounds(c)[2] < 0.0);

        assert!(far.is_some_and(|c| s.tree().children(c).all(|g| !wanted.contains(&g))));
    }

    #[test]
    fn the_nodes_refined_on_the_way_are_asked_with_the_wanted_ones() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };

        s.policy.ask_refined = true;
        s.update(&source, &Wants(vec![(2, 1, 1)]), Motion::ARRIVED, 0.0);
        assert_eq!(tiles(&s, s.refined()), [(0, 0, 0), (1, 0, 0)]);

        let mut all = asked(&mut s);

        all.sort_unstable();
        assert_eq!(all, [(0, 0, 0), (1, 0, 0), (2, 1, 1)]);
    }

    #[test]
    fn past_the_budget_of_weight_a_node_is_drawn_rather_than_refined() {
        let mut s = streaming();
        let source = Quadtree { deepest: 2 };
        let view = Wants(vec![(1, 0, 0), (1, 1, 0)]);

        s.policy.max_weight = 10;
        s.update(&source, &view, Motion::ARRIVED, 0.0);
        assert_eq!(tiles(&s, s.wanted()), view.0);

        // The root's content weighs more than the budget: its children are not reached
        s.weigh(node_of(&s, (0, 0, 0)), 11);
        s.update(&source, &view, Motion::ARRIVED, 1.0);
        assert_eq!(tiles(&s, s.wanted()), [(0, 0, 0)]);
    }

    /// A quadtree whose source knows each tile's weight before it loads: `weight` for every tile of level 1
    struct Weighed {
        weight: usize,
    }

    impl Source for Weighed {
        fn roots(&self, out: &mut Vec<Node>) {
            Quadtree { deepest: 2 }.roots(out);
        }

        fn children(&self, key: u64, out: &mut Vec<Node>) {
            Quadtree { deepest: 2 }.children(key, out);
        }

        fn weight(&self, key: u64) -> usize {
            if tile(key).0 == 1 { self.weight } else { 0 }
        }
    }

    #[test]
    fn a_weight_the_source_knows_counts_before_the_content_loads() {
        let mut s = streaming();
        let view = Wants(vec![(2, 0, 0), (2, 2, 0)]);

        s.policy.max_weight = 10;
        // Each tile of level 1 weighs more than the budget: drawn as they are, not refined, though none is loaded
        s.update(&Weighed { weight: 11 }, &view, Motion::ARRIVED, 0.0);
        assert_eq!(tiles(&s, s.wanted()), [(1, 0, 0), (1, 1, 0)]);
    }
}
