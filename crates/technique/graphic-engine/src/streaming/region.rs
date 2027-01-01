//! Technique · streaming: the tree read down to its contents over a region the caller gives, whatever the view sees.
//! An example is the ground a 3D Tiles tileset covers under a vector tile. It does not know what the region is, only
//! which node keys meet it.

use super::Streaming;
use super::source::Source;
use crate::spatial::{CHILDREN_IN_CONTENT, CHILDREN_UNKNOWN, HAS_CONTENT};

/// What the walk of a region does at a node (`Streaming::explore`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RegionStep {
    /// The walk ends there, at a content to draw, at a leaf, or past the levels read
    Ends,
    /// Its children are still to read, from its source or from its content
    ToRead,
    /// Its children are walked through
    Through,
}

impl<C> Streaming<C> {
    /// Reads the tree over a region besides the view. The caller gives the region as a test on node keys, `meets`,
    /// and several regions at once are one test meeting any of them.
    ///
    /// The walk goes from the roots through the nodes of the region that have nothing to draw of their own, such as
    /// the file of a tileset or a tile that groups others. Their children are asked of `source`, or read from their
    /// content. A node still to read is asked for after the view's and the kept ones. It is never drawn, and never
    /// cancelled while it is explored. The walk ends at the first nodes with a content to draw, at the leaves, and
    /// past `levels`, the number of nodes with their children in their content that may be read on the way down from
    /// a root, the root's own included. `region_ends` gives those nodes.
    ///
    /// It is called at each update while the caller looks, as the tree grows when the contents read arrive, then with
    /// a test that meets nothing once the caller looks no longer
    pub fn explore<S: Source>(&mut self, source: &S, meets: impl Fn(u64) -> bool, levels: u32) {
        for &node in &self.explored {
            let state = &mut self.nodes[node as usize];

            state.explored = false;
            if !state.wanted_by(self.traversals) {
                state.wanted_since = None;
            }
        }
        self.explored.clear();
        self.plant(source);

        let mut next: Vec<(u32, u32)> = self.tree.roots().map(|root| (root, 0)).collect();
        let mut children = Vec::new();

        while let Some((node, read)) = next.pop() {
            if !meets(self.tree.key(node)) {
                continue;
            }

            let mut step = self.region_step(node, read, levels);

            // Children that the source computes are asked for now, then gone through
            if step == RegionStep::ToRead && !self.tree.has(node, CHILDREN_IN_CONTENT) {
                children.clear();
                source.children(self.tree.key(node), &mut children);
                self.add_children(source, node, &children);
                step = self.region_step(node, read, levels);
            }

            match step {
                RegionStep::Ends => {}
                RegionStep::ToRead => {
                    let state = &mut self.nodes[node as usize];

                    state.explored = true;
                    state.wanted_since.get_or_insert(f64::NEG_INFINITY);
                    self.explored.push(node);
                }
                RegionStep::Through => {
                    let read = read + u32::from(self.tree.has(node, CHILDREN_IN_CONTENT));

                    // What was read for the region stays while the caller looks at it
                    self.nodes[node as usize].visited = self.traversals;
                    next.extend(self.tree.children(node).map(|child| (child, read)));
                }
            }
        }
    }

    /// The nodes where the walk of `explore` with `meets` and `levels` ends. They are the first nodes with a content
    /// to draw, the leaves, the nodes past the levels read, and the nodes whose content could not be read because it
    /// is missing or failed last time. None while a node on the way is still to read
    #[must_use]
    pub fn region_ends(&self, meets: impl Fn(u64) -> bool, levels: u32) -> Option<Vec<u32>> {
        let mut ends = Vec::new();
        let mut next: Vec<(u32, u32)> = self.tree.roots().map(|root| (root, 0)).collect();

        while let Some((node, read)) = next.pop() {
            if !meets(self.tree.key(node)) {
                continue;
            }

            match self.region_step(node, read, levels) {
                RegionStep::Ends => ends.push(node),
                RegionStep::ToRead => {
                    let state = &self.nodes[node as usize];
                    let unreadable = self.tree.has(node, CHILDREN_IN_CONTENT) && (state.absent || state.failures > 0);

                    if !unreadable {
                        return None;
                    }
                    ends.push(node);
                }
                RegionStep::Through => {
                    let read = read + u32::from(self.tree.has(node, CHILDREN_IN_CONTENT));

                    next.extend(self.tree.children(node).map(|child| (child, read)));
                }
            }
        }

        Some(ends)
    }

    /// What the walk of a region does at `node`, under `read` nodes whose children came with their content, `levels`
    /// being the most that may be read (`explore`)
    fn region_step(&self, node: u32, read: u32, levels: u32) -> RegionStep {
        let unknown = self.tree.has(node, CHILDREN_UNKNOWN);

        if self.tree.has(node, CHILDREN_IN_CONTENT) {
            if read >= levels {
                RegionStep::Ends
            } else if unknown {
                RegionStep::ToRead
            } else if self.tree.children(node).is_empty() {
                RegionStep::Ends
            } else {
                RegionStep::Through
            }
        } else if self.tree.has(node, HAS_CONTENT) {
            RegionStep::Ends
        } else if unknown {
            RegionStep::ToRead
        } else if self.tree.children(node).is_empty() {
            RegionStep::Ends
        } else {
            RegionStep::Through
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spatial::Node;
    use crate::streaming::Motion;
    use crate::streaming::fixtures::{Wants, streaming};

    /// A country's buildings as the IGN's Bâtiments 3D has them: the root tileset's file (0) gives its root tile (1),
    /// whose children are two départements (10, 11), each an external tileset giving its own root tile (100 + its
    /// key), whose children are its cities (each an external tileset again: 1000 + 10 times the département's key)
    struct Country;

    fn node(key: u64, flags: u32) -> Node {
        Node {
            key,
            bounds: [0.0; 4],
            error: 1.0,
            flags,
        }
    }

    impl Source for Country {
        fn roots(&self, out: &mut Vec<Node>) {
            out.push(node(0, HAS_CONTENT | CHILDREN_IN_CONTENT));
        }

        fn children(&self, key: u64, out: &mut Vec<Node>) {
            let tileset = HAS_CONTENT | CHILDREN_IN_CONTENT;

            match key {
                1 => out.extend([node(10, tileset), node(11, tileset)]),
                110 | 111 => out.extend([
                    node(1000 + 10 * (key - 100), tileset),
                    node(1001 + 10 * (key - 100), tileset),
                ]),
                _ => {}
            }
        }
    }

    fn node_with_key(streaming: &Streaming<()>, key: u64) -> u32 {
        (0..streaming.tree().len() as u32)
            .find(|&n| streaming.tree().is_live(n) && streaming.tree().key(n) == key)
            .expect("the node is in the tree")
    }

    fn keys(streaming: &Streaming<()>, nodes: &[u32]) -> Vec<u64> {
        let mut keys: Vec<u64> = nodes.iter().map(|&n| streaming.tree().key(n)).collect();

        keys.sort_unstable();
        keys
    }

    #[test]
    fn a_region_out_of_view_has_its_tilesets_read_down_to_the_levels_asked() {
        let mut s = streaming();
        let nothing_in_view = Wants(Vec::new());
        // The region meets the first département and its cities, the second one's box but none of its cities
        let meets = |key: u64| matches!(key, 0 | 1 | 10 | 11 | 110 | 1100 | 1101);
        let explore = |s: &mut Streaming<()>| s.explore(&Country, meets, 2);

        // The root tileset first: nothing to say before it is read
        explore(&mut s);
        s.update(&Country, &nothing_in_view, Motion::ARRIVED, 0.0);
        assert_eq!(s.take_work().load.iter().map(|l| l.key).collect::<Vec<_>>(), [0]);
        assert_eq!(s.region_ends(meets, 2), None);
        s.children_loaded(node_with_key(&s, 0), &Country, &[node(1, 0)]);

        // The root tile's children asked of the source, the départements met read
        explore(&mut s);
        s.update(&Country, &nothing_in_view, Motion::STILL, 1.0);

        let mut load: Vec<u64> = s.take_work().load.iter().map(|l| l.key).collect();

        load.sort_unstable();
        assert_eq!(load, [10, 11]);
        assert_eq!(s.region_ends(meets, 2), None);
        s.children_loaded(node_with_key(&s, 10), &Country, &[node(110, 0)]);
        s.children_loaded(node_with_key(&s, 11), &Country, &[node(111, 0)]);

        // The cities are past the levels: not read, the region ends at them; nothing more asked
        explore(&mut s);
        s.update(&Country, &nothing_in_view, Motion::STILL, 2.0);
        assert_eq!(s.take_work().load, []);

        let ends = s.region_ends(meets, 2).expect("everything on the way is read");

        assert_eq!(keys(&s, &ends), [1100, 1101]);

        // Looking no longer: nothing explored, nothing wanted
        s.explore(&Country, |_| false, 2);
        assert_eq!(s.explored, [0u32; 0]);
    }

    #[test]
    fn a_region_ends_at_a_tileset_that_could_not_be_read() {
        let mut s = streaming();
        let nothing_in_view = Wants(Vec::new());
        let meets = |key: u64| key < 100;

        s.explore(&Country, meets, 2);
        s.update(&Country, &nothing_in_view, Motion::ARRIVED, 0.0);
        s.take_work();
        s.children_loaded(node_with_key(&s, 0), &Country, &[node(1, 0)]);
        s.explore(&Country, meets, 2);
        s.update(&Country, &nothing_in_view, Motion::STILL, 1.0);
        s.take_work();
        s.missing(node_with_key(&s, 10));
        assert_eq!(s.region_ends(meets, 2), None);
        s.failed(node_with_key(&s, 11), 1.0);

        // Neither asked again meanwhile: the region ends at both, each standing for its own ground
        let ends = s.region_ends(meets, 2).expect("nothing left to read");

        assert_eq!(keys(&s, &ends), [10, 11]);
    }
}
