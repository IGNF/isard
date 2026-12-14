//! The octree of a point cloud known page by page (`Hierarchy`): its nodes, what each holds (points, a hierarchy page
//! to read, nothing), placed once the reader's CRS gives their centers. The pages themselves are read by
//! `isard_layers::lidar::copc` (COPC), `ept`, `potree` and `potree1`; this octree goes when the traversal moves to
//! `isard-graphic-engine::streaming` (slice 21.2).

use glam::DVec3;
use isard_layers::lidar::copc::{Entry, Info, Key, MAX_PAGE, Page};
use std::collections::HashMap;

/// Most nodes of a hierarchy: a page past it is refused
pub const MAX_NODES: usize = 1 << 20;

/// What a node holds
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    /// A LAZ chunk of `count` points at `offset`, `size` bytes
    Points {
        /// Byte offset of the chunk in the file
        offset: u64,
        /// Bytes of the chunk
        size: u32,
        /// Points of the chunk
        count: u32,
    },
    /// Its page, not loaded yet: the node and those below it are in there
    Page(Page),
    /// No point (a node of no points, or one missing between a node and its parent)
    Empty,
}

/// A node of the octree, as far as the hierarchy knows it
pub struct Node {
    /// Its place in the octree
    pub key: Key,
    /// Its chunk, its page to load, or nothing
    pub content: Content,
    /// Its child nodes, indices in `Hierarchy::nodes`
    pub children: Vec<usize>,
    /// Where it is, set by the reader (`Hierarchy::place`): longitude, latitude (degrees) and ellipsoidal height of
    /// its center (metres)
    pub geodetic: DVec3,
    /// Radius of its bounding sphere (metres), set by `Hierarchy::place`
    pub radius: f64,
    /// Spacing of its points (metres), set by `Hierarchy::place`
    pub spacing: f64,
}

impl Node {
    /// A node of `content`, no child yet, not placed
    fn new(key: Key, content: Content) -> Self {
        Self {
            key,
            content,
            children: Vec::new(),
            geodetic: DVec3::ZERO,
            radius: 0.0,
            spacing: 0.0,
        }
    }
}

/// The octree of a COPC file, as far as its pages are loaded
pub struct Hierarchy {
    /// The COPC info of the file
    pub info: Info,
    /// All the nodes known, the root first; indices never change (nodes are only appended)
    pub nodes: Vec<Node>,
    /// The index in `nodes` of each key
    index: HashMap<Key, usize>,
    /// `MAX_NODES` (fewer in the tests)
    max_nodes: usize,
}

impl Hierarchy {
    /// The root alone, its page to load (node 0)
    #[must_use]
    pub fn new(info: Info) -> Self {
        let root = Node::new(Key::ROOT, Content::Page(info.root_page));

        Self {
            info,
            nodes: vec![root],
            index: HashMap::from([(Key::ROOT, 0)]),
            max_nodes: MAX_NODES,
        }
    }

    /// The page of a node, to load (its content `Page`)
    #[must_use]
    pub fn page(&self, node: usize) -> Option<Page> {
        match self.nodes.get(node)?.content {
            Content::Page(page) => Some(page),
            _ => None,
        }
    }

    /// Adds the entries of the page of `node`: the node itself and those below it (an entry outside its subtree is
    /// left out). Nodes missing between an entry and its parent are added empty. Returns the nodes added, to place.
    /// A page past `MAX_NODES` is refused whole; the node is then empty
    ///
    /// # Errors
    ///
    /// Errors when `node` is not in the tree ("no such node"), or when its entries would take the tree past
    /// `MAX_NODES` ("point cloud: more than … nodes"); the node is emptied either way
    pub fn add_page(&mut self, node: usize, mut entries: Vec<Entry>) -> Result<Vec<usize>, String> {
        let Some(top) = self.nodes.get(node).map(|n| n.key) else {
            return Err("no such node".into());
        };

        // The page is consumed whatever happens: the node holds what the page says of it, or nothing
        self.nodes[node].content = Content::Empty;
        entries.retain(|e| e.key.within(&top));

        // The nodes it would add: its entries and the empty ones missing above them (up to 20 an entry, the page's
        // entries alone counted let a page of disjoint deep entries add millions)
        let mut new = std::collections::HashSet::new();

        for e in &entries {
            let mut key = Some(e.key);

            while let Some(k) = key.filter(|k| !self.index.contains_key(k) && new.insert(*k)) {
                key = k.parent();
            }
        }
        if self.nodes.len().saturating_add(new.len()) > self.max_nodes {
            return Err(format!("point cloud: more than {} nodes", self.max_nodes));
        }

        // In any order: a child before its parent adds it empty, its entry then fills it
        let mut added = Vec::new();

        for e in entries {
            let content = match e.count {
                -1 if e.size > 0 && u64::from(e.size) <= MAX_PAGE => Content::Page(Page {
                    offset: e.offset,
                    size: u64::from(e.size),
                }),
                1.. if e.size > 0 => Content::Points {
                    offset: e.offset,
                    size: e.size,
                    count: e.count.unsigned_abs(),
                },
                _ => Content::Empty,
            };

            // The page's own node (or one it lists twice) takes the content
            if let Some(&i) = self.index.get(&e.key) {
                if i == node || self.nodes[i].content == Content::Empty {
                    self.nodes[i].content = content;
                }
                continue;
            }

            let i = self.insert(e.key, &mut added);

            self.nodes[i].content = content;
        }

        Ok(added)
    }

    /// The node of a key, added with the empty nodes missing above it
    fn insert(&mut self, key: Key, added: &mut Vec<usize>) -> usize {
        if let Some(&i) = self.index.get(&key) {
            return i;
        }

        // Under the root, always there: the recursion ends
        let parent = key.parent().map_or(0, |p| self.insert(p, added));
        let i = self.nodes.len();

        self.nodes.push(Node::new(key, Content::Empty));
        self.nodes[parent].children.push(i);
        self.index.insert(key, i);
        added.push(i);

        i
    }

    /// The center of a node's cube (CRS units), to place
    #[must_use]
    pub fn center(&self, node: usize) -> [f64; 3] {
        let (min, side) = self.nodes[node].key.cube(&self.info);

        min.map(|m| m + side / 2.0)
    }

    /// Places a node: its center's longitude, latitude and ellipsoidal height, and the metres of a CRS unit
    /// horizontally and vertically (its radius and spacing follow)
    pub fn place(&mut self, node: usize, geodetic: DVec3, metres: f64, vertical: f64) {
        let n = &mut self.nodes[node];
        let (_, side) = n.key.cube(&self.info);
        let half = side / 2.0;

        n.geodetic = geodetic;
        n.radius = (2.0 * (half * metres).powi(2) + (half * vertical).powi(2)).sqrt();
        n.spacing = self.info.spacing * metres / f64::from(1u32 << n.key.depth.min(31));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cube of 2 km about the origin: the hierarchy only needs a root page to start from
    fn info() -> Info {
        Info {
            center: [0.0; 3],
            halfsize: 1000.0,
            spacing: 10.0,
            root_page: Page { offset: 0, size: 0 },
        }
    }

    fn entry(depth: u32, x: u32, y: u32, z: u32, count: i32) -> Entry {
        Entry {
            key: Key { depth, x, y, z },
            offset: 1000,
            size: 10,
            count,
        }
    }

    #[test]
    fn pages_below_pages_load_later() {
        let mut h = Hierarchy::new(info());
        // The root page: the root, one child with its points, one child whose page is elsewhere, a grandchild whose
        // parent is missing (added empty), an entry outside the root's subtree is impossible here
        let added = h
            .add_page(
                0,
                vec![
                    entry(1, 1, 0, 0, -1),
                    entry(0, 0, 0, 0, 5),
                    entry(1, 0, 0, 0, 7),
                    entry(2, 3, 3, 3, 9),
                ],
            )
            .unwrap();

        assert_eq!(added.len(), 4);

        let child = h.index[&Key {
            depth: 1,
            x: 1,
            y: 0,
            z: 0,
        }];

        assert_eq!(h.page(child), Some(Page { offset: 1000, size: 10 }));

        let missing = h.index[&Key {
            depth: 1,
            x: 1,
            y: 1,
            z: 1,
        }];

        assert_eq!(h.nodes[missing].content, Content::Empty);
        assert_eq!(h.nodes[missing].children.len(), 1);

        // Its page: the node itself, a child; an entry of another subtree is left out
        let added = h
            .add_page(
                child,
                vec![entry(1, 1, 0, 0, 3), entry(2, 2, 0, 1, 4), entry(2, 0, 0, 0, 4)],
            )
            .unwrap();

        assert_eq!(added.len(), 1);
        assert!(matches!(h.nodes[child].content, Content::Points { count: 3, .. }));
        assert_eq!(h.nodes[child].children.len(), 1);
    }

    #[test]
    fn hierarchies_stay_within_their_bounds() {
        let mut h = Hierarchy::new(info());

        h.max_nodes = 10;

        let many: Vec<Entry> = (0..64).map(|i| entry(3, i % 8, i / 8, 0, 1)).collect();

        assert!(h.add_page(0, many).is_err());
        assert_eq!(h.nodes.len(), 1);
        assert_eq!(h.nodes[0].content, Content::Empty);
        // A page of a node already loaded adds nothing
        assert!(h.add_page(0, vec![entry(1, 0, 0, 0, 2)]).is_ok());
        assert!(h.add_page(99, vec![]).is_err());

        // Two deep entries, few as entries but with the nodes missing above them past the bound
        let mut h = Hierarchy::new(info());

        h.max_nodes = 10;
        assert!(
            h.add_page(0, vec![entry(6, 0, 0, 0, 1), entry(6, 63, 63, 63, 1)])
                .is_err()
        );
        assert_eq!(h.nodes.len(), 1);
    }
}
