//! The camera's state, without a GPU: where it stands and who placed it last, what its eye does not go through, the
//! user's grab and pivot, the camera held off what is in the way, its last frames, a flight's destination preloaded,
//! the relief it follows. The backend's engine holds it (`Navigation`) and moves the camera through it; what it asks of
//! the GPU (the relief and the surfaces drawn under a point) stays the backend's.

use glam::DVec2;
use isard_core::view::camera::{Camera, ReliefTops, View};

/// Least height of the eye above the relief and the buildings by default (metres, `setCollisions`)
pub const CLEARANCE: f64 = 2.0;

/// Who last placed the camera
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    /// Set by the application (`setCamera`, `setFirstPerson`): it keeps its center as the relief comes in
    App,
    /// Moved by the user (drag, zoom, turn): finer relief keeps the eye in place (`Camera::settle_elevation`)
    User {
        /// The camera as the user's last move left it (center, zoom, elevation): each settle onto finer relief starts
        /// from it, so that where the camera ends depends on the relief only, not on the order its tiles arrived in
        base: Option<(DVec2, f64, f64)>,
    },
}

/// What the camera's eye does not go through (`setCollisions`): the relief, the buildings (whatever is drawn: 3D
/// Tiles, extrusions, models), and its least height above them (metres)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collisions {
    /// The relief
    pub ground: bool,
    /// What is drawn standing (3D Tiles, extrusions, models)
    pub buildings: bool,
    /// The eye's least height above them (metres)
    pub clearance: f64,
}

impl Default for Collisions {
    fn default() -> Self {
        Self {
            ground: true,
            buildings: false,
            clearance: CLEARANCE,
        }
    }
}

/// The camera's state: what places it and what it remembers of the frames before
#[derive(Debug)]
pub struct Navigation {
    /// Where the camera stands
    pub camera: Camera,
    /// View of the last frame: what is on screen
    pub drawn: Option<View>,
    /// Last drag or zoom point (CSS pixels) and the altitude of the ground grabbed there (metres, exaggeration
    /// included): the next move from that point keeps the same ground point under the cursor
    pub grab: Option<(DVec2, f64)>,
    /// The point a drag turns the camera around (`setPivot`): Mercator, and its altitude (metres, exaggeration
    /// included); the center without one
    pub pivot: Option<(DVec2, f64)>,
    /// Who last placed the camera, which says how it follows finer relief (`follow_relief`)
    pub control: Control,
    /// What the camera's eye does not go through (`setCollisions`)
    pub collisions: Collisions,
    /// The camera's elevation and pitch as asked, while it is held off what is in the way (its arm hitting a surface):
    /// given back at the next frame and read by `camera`, so that a camera set at each frame (`follow`) is the same
    /// again once nothing is in the way
    pub held: Option<(f64, f64)>,
    /// Camera of the last frame and when it last changed (ms)
    pub last_camera: [u64; 5],
    /// When it last moved (ms): still until it first moves
    pub moved_at: f64,
    /// Destination of a camera flight, with a generation number
    pub preload: Option<(u64, Camera)>,
    /// The last preload's generation
    pub preload_generation: u64,
    /// The highest ground of the relief loaded per tile, what the tiles' selection lifts them to (`select_lifted`)
    pub relief_tops: ReliefTops,
    /// The relief's generation the camera last followed (`follow_relief`): finer relief arrived since asks a frame
    pub relief_followed: u64,
}

impl Default for Navigation {
    /// Over Paris, at zoom 13, placed by the application, nothing drawn yet
    fn default() -> Self {
        Self {
            camera: Camera::new(2.424_573, 48.845_726, 13.0),
            drawn: None,
            grab: None,
            pivot: None,
            control: Control::App,
            collisions: Collisions::default(),
            held: None,
            last_camera: [0; 5],
            moved_at: f64::NEG_INFINITY,
            preload: None,
            preload_generation: 0,
            relief_tops: ReliefTops::default(),
            relief_followed: 0,
        }
    }
}
