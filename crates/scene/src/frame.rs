//! What a layer of the scene reads to prepare a frame: the camera and its view, the relief and the raster draped on
//! it, the night, and the GPU's memory to write into. Made by the backend each frame (and for each layer: its drape);
//! no GPU object in it but the memory's port.

use isard_core::draw::gpu::Gpu;
use isard_core::draw::overlay::TilePool;
use isard_core::view::camera::{Camera, View};

/// A frame, as the scene's layers prepare it
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    /// The GPU's memory: what the layers make and write
    pub gpu: &'a dyn Gpu,
    /// The camera (its size in CSS pixels, its zoom)
    pub camera: &'a Camera,
    /// The frame's view
    pub view: &'a View,
    /// Device pixels per CSS pixel
    pub pixel_ratio: f64,
    /// The relief: its tiles and its vertical exaggeration; None on flat ground
    pub relief: Option<(&'a dyn TilePool, f32)>,
    /// The raster layer draped on the layer prepared, when it is on the map
    pub drape: Option<&'a dyn TilePool>,
    /// How dark the night is (0 to 1)
    pub night: f32,
}
