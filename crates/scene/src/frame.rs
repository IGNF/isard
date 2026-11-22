//! What a layer of the scene reads to prepare a frame: the camera and its view, the relief and the raster draped on
//! it, the night, the images the backend makes for the frame, and the GPU's memory to write into. Made by the backend each frame (and for each layer: its drape);
//! no GPU object in it but the memory's port.

use isard_core::draw::gpu::{Gpu, Object};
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
    /// The sun's view over the ground (its shadows), when the sun shines
    pub sun: Option<&'a View>,
    /// Device pixels per CSS pixel
    pub pixel_ratio: f64,
    /// The relief: its tiles and its vertical exaggeration; None on flat ground
    pub relief: Option<(&'a dyn TilePool, f32)>,
    /// The raster layer draped on the layer prepared, when it is on the map
    pub drape: Option<&'a dyn TilePool>,
    /// How dark the night is (0 to 1)
    pub night: f32,
    /// The canvas (device pixels)
    pub canvas: (u32, u32),
    /// Whether an effect reads the features' ids this frame (the picking's pass over the whole canvas)
    pub effect_ids: bool,
    /// The frame's time (ms, the host's clock): what fades in and out over time (the labels)
    pub now: f64,
    /// Whether the GPU draws into half floats (`TargetFormat::Heat`: a network's halo as a heat map)
    pub float_targets: bool,
    /// The images the backend makes for the frame, as the layers' groups bind them
    pub images: Images,
}

/// The images a backend makes for a frame (`gpu::Image`), by what the layers' groups bind: none where it makes none
#[derive(Clone, Copy, Debug, Default)]
pub struct Images {
    /// The icon atlas the patterns and symbols read, and its size (pixels)
    pub icons: Option<(Object, (u32, u32))>,
    /// The glyph atlas the symbols read (an array of pages), and the size of a page (pixels)
    pub glyphs: Option<(Object, (u32, u32))>,
    /// The solid scene's depth from the camera in a color (a layer asking for it: the labels hidden behind the
    /// buildings)
    pub scene_depth: Option<Object>,
    /// The relief's ground alone from the camera, its depth in a color (a layer asking for it, in relief)
    pub ground_depth: Option<Object>,
}
