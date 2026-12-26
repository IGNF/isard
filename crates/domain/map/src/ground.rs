//! What the camera and its navigation ask of the map about the ground: the relief's altitude under a point, from the
//! copy of its tiles kept on the CPU. Implemented by the relief's layer; the renderer's measures of what it drew (the
//! depth copy, the probes) are `navigation::Probes`.
//!
//! - `kept`: the copy of each elevation tile kept on the CPU and what the map reads of them (`KeptAltitudes`)
//! - `pyramid`: a tiled source's tiles as the quadtree the engine streams (`XyzSource`), a tile as a node of it
//! - `tiles`: the tiles the ground is drawn over where no raster layer gives them (`GroundTiles`)

pub mod kept;
pub mod pyramid;
pub mod tiles;

use glam::DVec2;

/// The relief's altitude under a point, without waiting for the GPU
pub trait Ground {
    /// The relief's altitude at a Mercator point (metres, exaggeration included), from the copy of its tiles kept on
    /// the CPU; None without relief or before its tiles
    fn relief_at(&self, m: DVec2) -> Option<f64>;
}
