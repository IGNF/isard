//! Technique · streaming: how a view sees the nodes of a tree, and how it moves. It does not know what a camera is.

use crate::spatial::SpatialTree;

/// How a view sees the nodes of a tree
pub trait View {
    /// How node `node` of `tree` appears in the view; None when it is out of view
    fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure>;

    /// Whether `node` is not to be asked for yet, though it may be in view. The content it would replace then stays
    /// drawn
    fn waits<C>(&self, _tree: &SpatialTree<C>, _node: u32) -> bool {
        false
    }
}

/// A node as a view sees it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    /// Its geometric error on screen (CSS pixels). The node is refined past `Streaming::max_error`
    pub error: f64,
    /// The order its content is wanted in, the lowest first. A view gives the lowest to the nodes near the screen's
    /// center or near the eye
    pub priority: f64,
}

/// How the view moves at an update (`Streaming::update`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    /// The view is not the last update's, so the nodes wanted and drawn are chosen again
    pub changed: bool,
    /// The view goes on moving, so a node is asked for only once it has been wanted for `REQUEST_AFTER_MS`
    pub moving: bool,
}

impl Motion {
    /// The view is the last update's
    pub const STILL: Self = Self {
        changed: false,
        moving: false,
    };
    /// The view is another one, at rest
    pub const ARRIVED: Self = Self {
        changed: true,
        moving: false,
    };
    /// The view is another one, still moving
    pub const MOVING: Self = Self {
        changed: true,
        moving: true,
    };
}
