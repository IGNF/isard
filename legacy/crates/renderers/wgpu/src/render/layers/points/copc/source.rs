//! A file of a point cloud: its URL, its head as read so far (its COPC info, its CRS, its hierarchy), the states of
//! its nodes; in a slot of the layer, numbered so that what arrives for a file closed since is told apart

use super::NodePoints;
use super::hierarchy::Crs;
use glam::DVec3;
use isard_engine::loading::States;
use isard_layers::lidar::points::Layout;
use lidar::copc::Hierarchy;
use std::collections::HashMap;

/// How a cloud keeps its nodes
pub(super) enum Format {
    /// A COPC file: each node a LAZ chunk of it, read by a range request, decompressed as its LAZ VLR says
    Copc { laz: Vec<u8> },
    /// An EPT: each node a LAZ file beside its `ept.json` (`base`: the folder, its trailing `/` included), each
    /// hierarchy file too
    Ept { base: String },
    /// A Potree 2.0: its hierarchy's chunks ranges of `hierarchy.bin`, its nodes ranges of `octree.bin`, beside its
    /// `metadata.json` (`base`: the folder), stored as `layout` says
    Potree {
        base: String,
        layout: isard_layers::lidar::potree::Layout,
    },
    /// A Potree 1.x: each node a file (`r….bin`, `.laz` or `.las`) in the octree's folder (`base`, its trailing `/`
    /// included), each hierarchy file (`r….hrc`) every `step` levels
    Potree1 {
        base: String,
        step: u32,
        nodes: isard_layers::lidar::potree1::Nodes,
    },
}

/// A file once its head is read
pub(super) struct Cloud {
    pub(super) format: Format,
    pub(super) hierarchy: Hierarchy,
    pub(super) crs: Crs,
    pub(super) layout: Layout,
    /// Points of the whole cloud
    pub(super) points: u64,
    /// The LAS point format of a COPC file (an EPT's nodes say theirs)
    pub(super) point_format: Option<u8>,
    /// The lowest and highest altitudes of its points (CRS z)
    pub(super) altitudes: [f64; 2],
    /// The WKT of its CRS, as the file gives it
    pub(super) wkt: Option<String>,
    /// Its points have colors (LAS point formats 2, 3, 7 and 8; an EPT's schema with them, a Potree's attributes)
    pub(super) colors: bool,
}

impl Cloud {
    /// Its points have colors
    pub(super) fn has_colors(&self) -> bool {
        self.colors
    }

    /// The URL of a node's own file, for the formats of a file a node (EPT, Potree 1.x): its points, or its
    /// hierarchy (`hierarchy`); None for the others
    pub(super) fn node_url(&self, node: usize, hierarchy: bool) -> Option<String> {
        let key = self.hierarchy.nodes.get(node)?.key;

        match &self.format {
            Format::Ept { base } => {
                let (folder, extension) = if hierarchy {
                    ("ept-hierarchy", "json")
                } else {
                    ("ept-data", "laz")
                };

                Some(format!(
                    "{base}{folder}/{}.{extension}",
                    isard_layers::lidar::ept::key_name(&key)
                ))
            }
            Format::Potree1 { base, step, nodes } => {
                let extension = match nodes {
                    _ if hierarchy => "hrc",
                    isard_layers::lidar::potree1::Nodes::Binary(_) => "bin",
                    isard_layers::lidar::potree1::Nodes::Las(extension) => extension,
                };

                Some(format!(
                    "{base}{}",
                    isard_layers::lidar::potree1::path(&key, *step, extension)
                ))
            }
            Format::Copc { .. } | Format::Potree { .. } => None,
        }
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
    crate::host::error(&format!("Point cloud {url}: {error}"));
}
