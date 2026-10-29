//! What a layer is to the engine. The raster layers are the ground: the engine composites them in one pass over the
//! relief. Everything drawn over the ground (networks, 3D Tiles…) is a `Layer`: a new kind of layer is a type that
//! implements it, with its own JavaScript API in its own module (`#[wasm_bindgen] impl Engine`), and the engine itself
//! does not change.

use crate::render::raster::{RasterPass, RasterSource};
use geo::view::camera::{Camera, View};
use std::any::Any;

/// How tiles load and show: the engine's two profiles
#[derive(Clone, Copy, Debug)]
pub struct Loading {
    /// New tiles fade in over their stand-in during this time (ms); 0: they show at once
    pub fade_ms: f64,
    /// During a camera flight, the levels flown through are skipped (Cesium's skip LOD)
    pub skip_levels_in_flight: bool,
    /// While the camera moves, covered tiles off the screen center wait (foveated loading)
    pub defer_off_center: bool,
    /// Time spent uploading arrived tiles to the GPU per frame and layer (ms; at least one tile)
    pub upload_budget_ms: f64,
    /// Requests in flight per raster layer at most
    pub raster_requests: usize,
    /// Requests in flight per 3D Tiles layer at most
    #[cfg_attr(
        not(feature = "tiles3d"),
        expect(dead_code, reason = "read by the 3D Tiles layers only")
    )]
    pub mesh_requests: usize,
}

impl Loading {
    /// Everything visible loads and shows as soon as it arrives (the default)
    pub const IMMEDIATE: Self = Self {
        fade_ms: 0.0,
        skip_levels_in_flight: false,
        defer_off_center: false,
        upload_budget_ms: 8.0,
        raster_requests: 24,
        mesh_requests: 20,
    };
    /// Fewer downloads while moving, tiles fading in: smoother on slow networks and GPUs
    pub const SMOOTH: Self = Self {
        fade_ms: 200.0,
        skip_levels_in_flight: true,
        defer_off_center: true,
        upload_budget_ms: 3.0,
        raster_requests: 16,
        mesh_requests: 12,
    };
}

/// What a layer gets to draw a frame
pub struct Frame<'a> {
    /// The WebGL2 context, in the state `gl::reset_state` sets (a layer sets back what it changes)
    pub gl: &'a glow::Context,
    /// The same context, for uploads straight from JavaScript typed arrays
    #[cfg_attr(
        not(feature = "tiles3d"),
        expect(dead_code, reason = "read by the 3D Tiles layers only")
    )]
    pub raw: &'a web_sys::WebGl2RenderingContext,
    /// The engine's camera (its size in CSS pixels)
    pub camera: &'a Camera,
    /// The view this frame is drawn from (or the picking pass)
    pub view: &'a View,
    /// Device pixels per CSS pixel
    pub pixel_ratio: f64,
    /// Frame number
    #[cfg_attr(
        not(feature = "tiles3d"),
        expect(dead_code, reason = "read by the 3D Tiles layers only")
    )]
    pub number: u64,
    /// How tiles load and show (`setImmediateLoading`)
    #[cfg_attr(
        not(feature = "tiles3d"),
        expect(dead_code, reason = "read by the 3D Tiles layers only")
    )]
    pub loading: Loading,
    /// The relief, if any: its elevation source and vertical exaggeration
    pub relief: Option<(&'a RasterSource, f32)>,
    /// The ground drawn so far this frame: its tiles can be drawn again (`RasterPass::redraw`)
    pub ground: &'a RasterPass,
    /// Fog of the atmosphere: color and range (see `Atmosphere::fog`)
    pub fog: Option<([f32; 3], [f32; 2])>,
    /// The glyph atlas of the symbol layers and its size, once the page has made one
    pub glyphs: Option<(glow::Texture, (i32, i32))>,
    /// The icon atlas of the symbol layers and its size, once the page has made one
    pub icons: Option<(glow::Texture, (i32, i32))>,
    /// How dark the night is, 0 to 1 (`setSun`): the labels turn light on dark
    pub night: f32,
    /// The depth of the relief's ground this frame (device pixels, a depth texture), for a layer that asked for it
    /// (`Layer::wants_ground_depth`)
    pub ground_depth: Option<glow::Texture>,
    /// The solid scene's depth seen from the camera this frame (the relief, buildings, trees and models; device pixels,
    /// a depth texture), for a layer that asked for it (`Layer::wants_scene_depth`)
    pub scene_depth: Option<glow::Texture>,
    /// The raster layer draped on this layer (`Layer::drape`), when it is on the map
    #[cfg_attr(
        not(feature = "tiles3d"),
        expect(dead_code, reason = "read by the 3D Tiles layers only")
    )]
    pub drape: Option<&'a RasterSource>,
}

/// A layer drawn over the ground. The frame starts with blending on, back faces culled, no depth test: a layer that
/// changes this state sets it back.
///
/// The names follow one convention: `draw` (this trait's) loads what the view needs and draws it; its loading half,
/// when it is a step of its own, is a `prepare`; the GPU half, shared by the color, picking, depth and light passes,
/// a `draw_*` (`draw_meshes`, `draw_blocks`, `draw_ranges`…); `render` is the engine's frame only.
pub trait Layer: Any {
    /// Loads what the view needs and draws it; true while content is still loading (a new frame will be asked
    /// through `redraw`)
    fn draw(&mut self, frame: &Frame) -> bool;

    /// The raster layer draped on its faces (its id), given to its `draw` as `Frame::drape`
    fn drape(&self) -> Option<u32> {
        None
    }

    /// Whether `pick` finds features of this layer
    fn pickable(&self) -> bool {
        false
    }

    /// Picking pass into the bound framebuffer, blending and culling off: each feature drawn with its index + 1 in RGB
    /// (24 bits, little end in red) and `layer` in alpha
    fn draw_pick(&self, _frame: &Frame, _layer: u8) {}

    /// Its solid surfaces (blocks, meshes) into the bound depth target (with a stencil), color writes off and depth
    /// test on: what may hide the ground or other surfaces from a point (the viewshed's depth passes). `frame.view` may
    /// be another viewpoint than the frame's; what is drawn is what the frame selected
    fn draw_depth(&self, _frame: &Frame) {}

    /// Whether it is drawn over the sun's shadows and the night, untouched by them (the labels): with a sun, such
    /// layers are drawn last, in their order, over everything else darkened and lit
    fn above_shadows(&self) -> bool {
        false
    }

    /// Its lights at night (`night`: how dark, 0 to 1), added to the frame once the night has darkened it, before the
    /// labels: lit windows, streets. Depth tested against the frame, blending additive (`ONE`, `ONE`): what it changes
    /// besides, it sets back
    fn draw_lights(&self, _frame: &Frame, _night: f32) {}

    /// Whether it draws on the ground's tiles of the frame (`RasterPass::redraw`), which are then drawn even with no
    /// raster layer nor relief under it
    fn draws_on_ground(&self) -> bool {
        false
    }

    /// Whether it carries its own ground (a textured mesh of a city: its streets as its roofs), which a camera
    /// without relief settles on; the layers standing on the map's ground (blocks, models) do not
    fn carries_ground(&self) -> bool {
        false
    }

    /// Feature at a ground position (Mercator), for the layers picked on the CPU (fills), at the camera's zoom
    fn pick_ground(&self, _m: glam::DVec2, _zoom: f64) -> Option<u32> {
        None
    }

    /// Whether `pick_ground` may find features (the picking then needs the ground position under the cursor)
    fn picks_ground(&self) -> bool {
        false
    }

    /// Whether it needs the depth of the relief's ground to draw at this zoom (`Frame::ground_depth`: the patterns of
    /// the fills lying on it)
    fn wants_ground_depth(&self, _zoom: f64) -> bool {
        false
    }

    /// Whether it needs the solid scene's depth to draw (`Frame::scene_depth`: the labels hidden by the buildings)
    fn wants_scene_depth(&self) -> bool {
        false
    }

    /// Places its labels before the frame is drawn, the top layer first, all layers sharing one collision grid; not
    /// `full`, the labels already placed only follow the camera, their boxes as they were. Whether it waits for a full
    /// placement (the camera moved since its last)
    fn place(&mut self, _frame: &Frame, _grid: &mut geo::collision::Grid, _full: bool) -> bool {
        false
    }

    /// Layer `id` was removed: references to it (a network coloring buildings) are dropped
    fn forget(&mut self, _id: u32) {}

    /// Frees its GPU objects and stops its downloads; the layer is dropped right after
    fn delete(&mut self, gl: &glow::Context);
}
