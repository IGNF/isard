//! Technique · streaming: what a source tells the traversal of its tree. It does not know how the contents load.

use crate::spatial::Node;

/// What a source tells of its tree: its roots, and the children of a node that it can compute, such as the four of a
/// vector tile or the eight of an octree's cell. A node whose children come with its content instead has the flag
/// `spatial::CHILDREN_IN_CONTENT`, and they are given to `Streaming::children_loaded`
pub trait Source {
    /// The roots of the tree, into `out`
    fn roots(&self, out: &mut Vec<Node>);

    /// The children of node `key`, into `out`; none for a leaf
    fn children(&self, key: u64, out: &mut Vec<Node>);

    /// The weight of the content of node `key`, counted against `Policy::max_weight`, when the source knows it before the
    /// content loads. A point cloud does, since each of its entries says how many points it has. It is 0 when the weight
    /// is told once the content is loaded (`Streaming::weigh`)
    fn weight(&self, _key: u64) -> usize {
        0
    }
}
