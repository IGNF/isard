//! A file of a point cloud: its URL, its head as read so far (its COPC info, its CRS, its hierarchy), the states of
//! its nodes; in a slot of the layer, numbered so that what arrives for a file closed since is told apart

use super::NodePoints;
use super::hierarchy::Crs;
use crate::js;
use crate::render::tiles3d::state::States;
use glam::DVec3;
use pointcloud::copc::{Copc, Hierarchy};
use pointcloud::points::Layout;
use std::collections::HashMap;

/// A file once its head is read
pub(super) struct Cloud {
    pub(super) copc: Copc,
    pub(super) hierarchy: Hierarchy,
    pub(super) crs: Crs,
    pub(super) layout: Layout,
}

impl Cloud {
    /// Its points have colors (LAS point formats 7 and 8)
    pub(super) fn has_colors(&self) -> bool {
        self.layout.format >= 7
    }
}

/// Where a file's head is
pub(super) enum HeadState {
    /// To ask for, as the rate allows
    Waiting,
    /// Asked for (`attempt` 0 the first time)
    Asking(u32),
    /// Asked again after this time (ms), its last attempt failed
    Cooling(u32, f64),
    /// Read: the file is open
    Read,
    /// Given up: not COPC, a CRS the page does not know, the network every time
    Failed,
}

/// A file of the cloud
pub(super) struct Source {
    pub(super) url: String,
    /// Told apart from the file in the same slot before or after it
    pub(super) number: u32,
    pub(super) head: HeadState,
    pub(super) cloud: Option<Cloud>,
    pub(super) states: States<NodePoints>,
    /// Where each node requested is: its anchor, vertical and altitude, for its upload
    pub(super) anchors: HashMap<usize, (DVec3, DVec3, f64)>,
    /// Pages loading, and pages that failed (asked again after this time, ms)
    pub(super) pages: HashMap<usize, Option<f64>>,
}

impl Source {
    pub(super) fn new(url: String, number: u32) -> Self {
        Self {
            url,
            number,
            head: HeadState::Waiting,
            cloud: None,
            states: States::default(),
            anchors: HashMap::new(),
            pages: HashMap::new(),
        }
    }

    /// Its head or pages are on their way: frames are needed until they come
    pub(super) fn reading(&self) -> bool {
        matches!(self.head, HeadState::Asking(_)) || self.pages.values().any(Option::is_none)
    }
}

/// An error of a file, in the console
pub(super) fn fail(url: &str, error: &str) {
    js::error(&format!("Point cloud {url}: {error}"));
}
