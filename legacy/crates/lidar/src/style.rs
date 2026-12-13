//! The point clouds' default palette and ramp of the altitudes as `isard_scene::lidar::points` reads them, from
//! `isard_layers::lidar::style`. Kept only for that module, which slice 21.3 moves to
//! `isard-graphic-engine::renderer::points`: whichever of slices 21.1 and 21.3 merges second deletes this file.

pub use isard_layers::lidar::style::{ELEVATION_RAMP, palette, ramp_texels};
