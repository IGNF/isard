//! The `SpatialTree`: the one tree of every hierarchical source (vector tiles today; terrain, rasters, 3D Tiles and
//! point clouds as they are ported). A quadtree or an octree, or a tree with any number of children per node, laid out
//! as columns (a Structure of Arrays) with `u32` indices and no pointer, so that its columns can go to the GPU as
//! storage buffers unchanged.
//!
//! The tree holds what each node is and where it sits: the key its source knows it by, its bounding sphere, its
//! geometric error, its parent and its children. The children of a node are one contiguous block. Its last column,
//! `content`, holds what the engine loaded for a node (`C`: its buffers on the GPU and what the picking reads of it),
//! chosen by whoever holds the tree. Which nodes a view wants, and when a content is loaded or let go, are
//! `streaming`'s.

use glam::DVec3;
use std::ops::Range;

/// The index of no node: the parent of a root
pub const NO_NODE: u32 = u32::MAX;

/// The node's children are drawn with it, each adding to it (3D Tiles' `ADD`, a point cloud's levels); without this
/// flag they replace it (3D Tiles' `REPLACE`, vector tiles, terrain)
pub const REFINE_ADD: u32 = 1;
/// The node has content to load (a tile of a source); without it, there is nothing to load or draw for it
pub const HAS_CONTENT: u32 = 1 << 1;
/// The node's children were not asked of its source yet. The tree sets it on every new node and clears it when the
/// children are added (none, for a leaf)
pub const CHILDREN_UNKNOWN: u32 = 1 << 2;
/// The node's children come with its content (a 3D Tiles' external tileset or subtree of implicit tiling; COPC's
/// hierarchy pages): its source does not compute them, the load of its content gives them
/// (`Streaming::children_loaded`), after which it has nothing to draw of its own and is gone through whenever reached
/// (the root of the tileset below carries the error, as Cesium goes through an external tileset)
pub const CHILDREN_IN_CONTENT: u32 = 1 << 3;
/// The slot holds no node: it was removed, and waits on the free list
const FREE: u32 = 1 << 31;

/// A node as its source describes it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    /// The source's own name for the node (for a vector tile, its level, column and row packed): the tree never reads
    /// it
    pub key: u64,
    /// Bounding sphere: center relative to the tree's origin, then radius
    pub bounds: [f32; 4],
    /// Geometric error (metres): how far the node's content may be from the full detail
    pub error: f32,
    /// `REFINE_ADD`, `HAS_CONTENT`, `CHILDREN_IN_CONTENT`
    pub flags: u32,
}

/// A tree of nodes in columns, one entry per node in each, `C` the content the engine loads for a node. Removed nodes
/// leave their slots on a free list, reused by the next block of children of the same size
#[derive(Clone, Debug)]
pub struct SpatialTree<C> {
    /// The f64 anchor every bounding sphere is relative to (ECEF, or Mercator for a map's tiles)
    pub origin: DVec3,
    key: Vec<u64>,
    bounds: Vec<[f32; 4]>,
    error: Vec<f32>,
    parent: Vec<u32>,
    /// First child and count: the children of a node are `first..first + count`
    children: Vec<[u32; 2]>,
    flags: Vec<u32>,
    /// What the engine holds for each node: None until its content is loaded, and once it is let go
    content: Vec<Option<C>>,
    /// The roots: the first slots, set once
    roots: Range<u32>,
    /// Blocks of slots given back (first and count), reused by a block of children of the same count
    free: Vec<[u32; 2]>,
    /// Nodes in the tree, the free slots apart
    live: usize,
}

impl<C> SpatialTree<C> {
    /// An empty tree anchored at `origin`
    #[must_use]
    pub fn new(origin: DVec3) -> Self {
        Self {
            origin,
            key: Vec::new(),
            bounds: Vec::new(),
            error: Vec::new(),
            parent: Vec::new(),
            children: Vec::new(),
            flags: Vec::new(),
            content: Vec::new(),
            roots: 0..0,
            free: Vec::new(),
            live: 0,
        }
    }

    /// Sets the roots of an empty tree; ignored once it has some
    pub fn set_roots(&mut self, roots: &[Node]) {
        if !self.key.is_empty() {
            return;
        }

        self.roots = self.push(roots, NO_NODE);
    }

    /// The roots
    #[must_use]
    pub fn roots(&self) -> Range<u32> {
        self.roots.clone()
    }

    /// Slots in the tree, the free ones included: every column is this long, a node's index below it
    #[must_use]
    pub fn len(&self) -> usize {
        self.key.len()
    }

    /// Whether the tree has no node
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Nodes in the tree, the free slots apart
    #[must_use]
    pub fn live(&self) -> usize {
        self.live
    }

    /// The source's key of `node`
    #[must_use]
    pub fn key(&self, node: u32) -> u64 {
        self.key[node as usize]
    }

    /// The bounding sphere of `node`: center relative to `origin`, radius
    #[must_use]
    pub fn bounds(&self, node: u32) -> [f32; 4] {
        self.bounds[node as usize]
    }

    /// The geometric error of `node` (metres)
    #[must_use]
    pub fn error(&self, node: u32) -> f32 {
        self.error[node as usize]
    }

    /// The parent of `node`, `NO_NODE` for a root
    #[must_use]
    pub fn parent(&self, node: u32) -> u32 {
        self.parent[node as usize]
    }

    /// The children of `node` (none for a leaf, or while `CHILDREN_UNKNOWN`)
    #[must_use]
    pub fn children(&self, node: u32) -> Range<u32> {
        let [first, count] = self.children[node as usize];

        first..first + count
    }

    /// Whether `node` has `flag` (`REFINE_ADD`, `HAS_CONTENT`, `CHILDREN_UNKNOWN`, `CHILDREN_IN_CONTENT`)
    #[must_use]
    pub fn has(&self, node: u32, flag: u32) -> bool {
        self.flags[node as usize] & flag != 0
    }

    /// The content held for `node`, None while none is loaded
    #[must_use]
    pub fn content(&self, node: u32) -> Option<&C> {
        self.content.get(node as usize)?.as_ref()
    }

    /// The content held for `node`, to change
    pub fn content_mut(&mut self, node: u32) -> Option<&mut C> {
        self.content.get_mut(node as usize)?.as_mut()
    }

    /// The contents held, each with its node, in the order of the nodes
    pub fn contents(&self) -> impl Iterator<Item = (u32, &C)> {
        (0u32..)
            .zip(&self.content)
            .filter_map(|(node, content)| Some((node, content.as_ref()?)))
    }

    /// The contents held, each with its node, in the order of the nodes, to change
    pub fn contents_mut(&mut self) -> impl Iterator<Item = (u32, &mut C)> {
        (0u32..)
            .zip(&mut self.content)
            .filter_map(|(node, content)| Some((node, content.as_mut()?)))
    }

    /// Holds `content` for `node`; the content it replaces, to let go
    pub fn set_content(&mut self, node: u32, content: C) -> Option<C> {
        self.content[node as usize].replace(content)
    }

    /// Lets go of the content of `node`: the content, to free
    pub fn take_content(&mut self, node: u32) -> Option<C> {
        self.content.get_mut(node as usize)?.take()
    }

    /// Whether slot `node` holds a node (not one removed, waiting on the free list)
    #[must_use]
    pub fn is_live(&self, node: u32) -> bool {
        self.flags.get(node as usize).is_some_and(|f| f & FREE == 0)
    }

    /// The columns as they go to the GPU: every node's bounding sphere, then every node's geometric error (a free
    /// slot's are those of the node it last held)
    #[must_use]
    pub fn columns(&self) -> (&[[f32; 4]], &[f32]) {
        (&self.bounds, &self.error)
    }

    /// Adds the children of `parent`, as its source describes them (none: it is a leaf), and clears its
    /// `CHILDREN_UNKNOWN`. Ignored if its children are known already
    pub fn add_children(&mut self, parent: u32, children: &[Node]) {
        if !self.has(parent, CHILDREN_UNKNOWN) {
            return;
        }

        let block = self.push(children, parent);

        self.children[parent as usize] = [block.start, block.end - block.start];
        self.flags[parent as usize] &= !CHILDREN_UNKNOWN;
    }

    /// Adds the children of `parent` read from its content (an external tileset, a subtree), none if there are none:
    /// its content was its children (`CHILDREN_IN_CONTENT`, set if its source did not tell), it has nothing to draw
    /// of its own (`HAS_CONTENT` cleared). Ignored if it has children already
    pub fn add_children_from_content(&mut self, parent: u32, children: &[Node]) {
        if !self.children(parent).is_empty() {
            return;
        }

        let block = self.push(children, parent);
        let flags = &mut self.flags[parent as usize];

        self.children[parent as usize] = [block.start, block.end - block.start];
        *flags = (*flags | CHILDREN_IN_CONTENT) & !(CHILDREN_UNKNOWN | HAS_CONTENT);
    }

    /// Removes the children of `parent` and all their descendants, giving their slots back, and sets its
    /// `CHILDREN_UNKNOWN` again (its source is asked again when a traversal reaches it; children read from its content
    /// are loaded again: `HAS_CONTENT`). `removed` is called with
    /// each node removed, deepest first, and the content it held, so that what the caller keeps per node is let go
    pub fn remove_children(&mut self, parent: u32, removed: &mut impl FnMut(u32, Option<C>)) {
        let block = self.children(parent);

        for child in block.clone() {
            self.remove_children(child, removed);
            self.flags[child as usize] = FREE;
            removed(child, self.content[child as usize].take());
        }

        if !block.is_empty() {
            self.free.push([block.start, block.end - block.start]);
            self.live -= block.len();
        }

        self.children[parent as usize] = [0, 0];
        self.flags[parent as usize] |= CHILDREN_UNKNOWN;
        if self.has(parent, CHILDREN_IN_CONTENT) {
            self.flags[parent as usize] |= HAS_CONTENT;
        }
    }

    /// Writes `nodes` into a block of slots (a free block of the same count, else new slots at the end), their
    /// parent `parent`, their children unknown; the block
    fn push(&mut self, nodes: &[Node], parent: u32) -> Range<u32> {
        let count = nodes.len() as u32;
        let first = if let Some(index) = self.free.iter().position(|&[_, c]| c == count) {
            self.free.swap_remove(index)[0]
        } else {
            let first = self.key.len() as u32;
            let end = self.key.len() + nodes.len();

            self.key.resize(end, 0);
            self.bounds.resize(end, [0.0; 4]);
            self.error.resize(end, 0.0);
            self.parent.resize(end, NO_NODE);
            self.children.resize(end, [0, 0]);
            self.flags.resize(end, 0);
            self.content.resize_with(end, || None);

            first
        };

        for (slot, node) in (first as usize..).zip(nodes) {
            self.key[slot] = node.key;
            self.bounds[slot] = node.bounds;
            self.error[slot] = node.error;
            self.parent[slot] = parent;
            self.children[slot] = [0, 0];
            self.flags[slot] = (node.flags & (REFINE_ADD | HAS_CONTENT | CHILDREN_IN_CONTENT)) | CHILDREN_UNKNOWN;
            self.content[slot] = None;
        }

        self.live += nodes.len();

        first..first + count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(key: u64) -> Node {
        Node {
            key,
            bounds: [0.0, 0.0, 0.0, 1.0],
            error: 1.0,
            flags: HAS_CONTENT,
        }
    }

    #[test]
    fn children_are_one_block_under_their_parent() {
        let mut tree = SpatialTree::<()>::new(DVec3::ZERO);

        tree.set_roots(&[node(0)]);
        assert!(tree.has(0, CHILDREN_UNKNOWN));
        tree.add_children(0, &[node(1), node(2), node(3), node(4)]);

        assert!(!tree.has(0, CHILDREN_UNKNOWN));
        assert_eq!(tree.children(0), 1..5);
        assert_eq!(tree.children(0).map(|c| tree.key(c)).collect::<Vec<_>>(), [1, 2, 3, 4]);
        assert!(
            tree.children(0)
                .all(|c| tree.parent(c) == 0 && tree.has(c, CHILDREN_UNKNOWN))
        );
        assert_eq!(tree.parent(0), NO_NODE);
        assert_eq!(tree.live(), 5);

        // A leaf: its children known, none
        tree.add_children(1, &[]);
        assert!(!tree.has(1, CHILDREN_UNKNOWN));
        assert!(tree.children(1).is_empty());
    }

    #[test]
    fn removed_children_give_their_slots_to_the_next_block_of_their_size() {
        let mut tree = SpatialTree::<()>::new(DVec3::ZERO);

        tree.set_roots(&[node(0)]);
        tree.add_children(0, &[node(1), node(2), node(3), node(4)]);
        tree.add_children(2, &[node(21), node(22), node(23), node(24)]);

        let mut removed = Vec::new();

        tree.remove_children(0, &mut |n, _| removed.push(n));

        // The grandchildren before their parents, every one told
        assert_eq!(removed.len(), 8);
        assert!(removed.iter().position(|&n| n == 5) < removed.iter().position(|&n| n == 2));
        assert!(tree.has(0, CHILDREN_UNKNOWN));
        assert_eq!(tree.live(), 1);

        // The slots reused, the tree no longer
        tree.add_children(0, &[node(9), node(10), node(11), node(12)]);
        assert_eq!(tree.len(), 9);
        assert_eq!(tree.live(), 5);
        assert!(tree.children(0).all(|c| tree.key(c) >= 9 && tree.parent(c) == 0));
    }

    #[test]
    fn children_read_from_a_content_take_its_place() {
        let mut tree = SpatialTree::<()>::new(DVec3::ZERO);
        let tileset = Node {
            flags: HAS_CONTENT | CHILDREN_IN_CONTENT,
            ..node(0)
        };

        tree.set_roots(&[tileset]);
        tree.add_children_from_content(0, &[node(1)]);
        assert_eq!(tree.children(0), 1..2);
        assert!(tree.has(0, CHILDREN_IN_CONTENT) && !tree.has(0, HAS_CONTENT) && !tree.has(0, CHILDREN_UNKNOWN));

        // Read again once removed: its content to load again
        tree.remove_children(0, &mut |_, _| {});
        assert!(tree.has(0, HAS_CONTENT) && tree.has(0, CHILDREN_UNKNOWN));

        // A node whose content turned out to be a tileset (its source did not tell)
        tree.add_children(0, &[node(2)]);
        tree.add_children(1, &[]);
        tree.add_children_from_content(1, &[node(3)]);
        assert!(tree.has(1, CHILDREN_IN_CONTENT) && tree.children(1).len() == 1);
    }

    #[test]
    fn a_removed_node_gives_its_content_back_and_its_slot_comes_back_empty() {
        let mut tree = SpatialTree::<&str>::new(DVec3::ZERO);

        tree.set_roots(&[node(0)]);
        tree.add_children(0, &[node(1), node(2)]);
        assert_eq!(tree.set_content(1, "tile 1"), None);
        assert_eq!(tree.set_content(1, "tile 1 again"), Some("tile 1"));
        assert_eq!(tree.content(1), Some(&"tile 1 again"));

        let mut given_back = Vec::new();

        tree.remove_children(0, &mut |n, content| given_back.push((n, content)));
        assert_eq!(given_back, [(1, Some("tile 1 again")), (2, None)]);

        tree.add_children(0, &[node(3), node(4)]);
        assert_eq!(tree.content(1), None);
        assert_eq!(tree.take_content(2), None);
    }
}
