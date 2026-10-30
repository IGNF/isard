//! The engine exported to JavaScript: the camera and its interactions, the ground (raster layers over the relief)
//! and the frame loop. The layers drawn over the ground (`Layer`) export their own methods, next to them. Its methods
//! are grouped by concern: the camera in `camera`, the settings in `settings`, the frame loop in `frame`, the picking
//! in `pick`, the surface under a point in `surface`, the sun's shadows and the night in `shadows`, the viewsheds in
//! `viewshed`, the panoramas in `panorama`; here the engine itself, its layers and what it reads of the view.

mod camera;
mod frame;
mod gpu_timing;
#[cfg(feature = "tiles3d")]
mod panorama;
mod pick;
mod settings;
mod shadows;
mod surface;
mod viewshed;

use crate::js;
use crate::layer::{Layer, Loading};
use crate::render::backdrop::globe::GlobeBase;
use crate::render::backdrop::sky::Sky;
use crate::render::gl::Grid;
use crate::render::raster::{RasterOptions, RasterPass, RasterSource};
use geo::view::camera::{Camera, View};
use glam::DVec2;
use glow::HasContext;
use pick::{AsyncPick, PickTarget};
use std::any::Any;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** Camera, with the conventions of MapLibre */
export interface Camera {
  center: [lon: number, lat: number];
  zoom: number;
  /** Degrees from the vertical, 0 to 70 */
  pitch: number;
  /** Degrees clockwise from the north */
  bearing: number;
}

/** The feature under a screen point */
export interface PickHit {
  /** Id of the layer */
  layer: number;
  /** Index of the feature in the layer (the edge of a network) */
  index: number;
}

/** Tile counters of a raster layer */
export interface RasterLayerStats {
  id: number;
  /** Tiles drawn in the last frame (stand-ins included) */
  drawn: number;
  /** Tiles held on the GPU */
  loaded: number;
  /** Requests in flight */
  inFlight: number;
  /** Arrived tiles waiting for their upload */
  queued: number;
  /** Drawn with an ancestor's texture: the tile itself is not loaded yet */
  standIns: number;
  /** Waiting before a new attempt after errors */
  cooling: number;
  /** Not served (404), covered by an ancestor */
  missing: number;
}
"#;

/// What the engine draws, bottom to top
enum Slot {
    /// The ground: consecutive raster layers are composited in one pass over the relief
    Raster(Box<RasterSource>),
    /// Drawn over the ground
    Layer(Box<dyn Layer>),
}

/// Who last placed the camera
enum Control {
    /// Set by the application (`setCamera`, `setFirstPerson`): it keeps its center as the relief comes in
    App,
    /// Moved by the user (drag, zoom, turn): finer relief keeps the eye in place (`Camera::settle_elevation`)
    User {
        /// The camera as the user's last move left it (center, zoom, elevation): each settle onto finer relief starts
        /// from it, so that where the camera ends depends on the relief only, not on the order its tiles arrived in
        base: Option<(glam::DVec2, f64, f64)>,
    },
}

/// A map on one canvas: its WebGL2 context, camera, ground (raster layers over the relief) and the layers over it.
/// Draws only when `render` is called (the JavaScript side calls it after `redraw` asks for a frame)
#[wasm_bindgen]
pub struct Engine {
    /// The WebGL2 context of the canvas, through `glow`
    pub(crate) gl: glow::Context,
    /// The same context as `web_sys` sees it: uploads straight from JavaScript typed arrays
    pub(crate) raw: web_sys::WebGl2RenderingContext,
    /// Pool of decoding workers for 3D Tiles (`load`, `abort`), set by the JavaScript side
    #[cfg_attr(
        not(feature = "tiles3d"),
        expect(dead_code, reason = "read by the 3D Tiles layers only")
    )]
    pub(crate) loader: Option<JsValue>,
    pub(crate) camera: Camera,
    pixel_ratio: f64,
    layers: Vec<(u32, Slot)>,
    next_id: u32,
    frame: u64,
    /// Asks the page for a new frame (the `redraw` callback of the constructor)
    pub(crate) redraw: Rc<dyn Fn()>,
    background: [f32; 3],
    /// The tile mesh shared by the ground and the globe base
    grid: Grid,
    globe: GlobeBase,
    sky: Sky,
    raster_pass: RasterPass,
    /// Relief under the raster layers: the elevation source and its vertical exaggeration
    terrain: Option<(RasterSource, f32)>,
    /// Camera of the last frame and when it last changed (ms)
    last_camera: [u64; 5],
    moved_at: f64,
    /// Destination of a camera flight, with a generation number
    preload: Option<(u64, Camera)>,
    preload_generation: u64,
    /// Offscreen target of the picking pass, created on the first pick
    pick_target: Option<PickTarget>,
    /// The pixel buffer of `requestPick` and the request waiting for the GPU
    async_pick: Option<AsyncPick>,
    /// How tiles load and show
    loading: Loading,
    /// View of the last frame: what is on screen, for the picking of positions
    drawn: Option<View>,
    /// Last drag or zoom point (CSS pixels) and the altitude of the ground grabbed there (metres, exaggeration
    /// included): the next move from that point keeps the same ground point under the cursor
    grab: Option<(DVec2, f64)>,
    /// The point a drag turns the camera around (`setPivot`): Mercator, and its altitude (metres, exaggeration
    /// included); the center without one
    pivot: Option<(DVec2, f64)>,
    /// Glyphs of the symbol layers
    pub(crate) glyphs: Option<crate::render::symbols::atlas::GlyphAtlas>,
    /// Icons of the symbol layers (RGBA, premultiplied)
    pub(crate) icons: Option<crate::render::symbols::atlas::IconAtlas>,
    /// Who last placed the camera, which says how it follows finer relief (`follow_relief`)
    control: Control,
    /// The relief's generation the camera last followed (`follow_relief`): finer relief arrived since asks a frame
    relief_followed: u64,
    /// Without relief, the surface under the camera's center (a mesh, buildings) the camera settles on: where it was
    /// measured (Mercator), when (ms) and its altitude (`surface_under_center`)
    surface_ground: Option<(glam::DVec2, f64, f64)>,
    /// The collision grid of the labels, kept from frame to frame
    label_grid: Option<geo::collision::Grid>,
    /// When the labels were last placed in full, their collisions worked out again (ms, `place_labels`)
    placed_at: f64,
    /// The relief's ground depth of the frame, for the layers that need it (`Layer::wants_ground_depth`), and the frame
    /// it was drawn for: drawn once, on demand
    ground_depth: std::cell::RefCell<(crate::render::gl::DepthTarget, u64)>,
    /// The solid scene's depth of the frame, for the layers that need it (`Layer::wants_scene_depth`) when the shadows
    /// did not draw it, and the frame it was drawn for
    scene_depth: std::cell::RefCell<(crate::render::gl::DepthTarget, u64)>,
    /// What can be seen from a point, drawn over the frame
    viewshed: Option<viewshed::Viewshed>,
    /// The sun's shadows, if a sun is set (`setSun`)
    shadows: Option<shadows::Shadows>,
    /// What reads the surface under a point (`surface`), made on the first query
    surface: Option<surface::Probe>,
    /// Layers shown on one side of a vertical line only (`setSwipe`)
    swipe: Option<Swipe>,
    /// The GPU time of the frame's parts, when profiling (`setGpuTiming`)
    #[cfg(feature = "gpu-timing")]
    gpu_timing: Option<gpu_timing::GpuTiming>,
    /// The panorama projected onto the scene (`setPanorama`), in the engine with 3D Tiles
    #[cfg(feature = "tiles3d")]
    panorama: Option<panorama::Panorama>,
}

/// A swipe: `layers` shown left of `x` (CSS pixels from the left of the canvas), or right of it; `others` on the
/// other side only
struct Swipe {
    x: f64,
    right: bool,
    layers: Vec<u32>,
    others: Vec<u32>,
}

#[wasm_bindgen]
impl Engine {
    /// `redraw` is called when the engine needs a new frame (a tile arrived); `antialias`: multisampled (default true)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the canvas gives no WebGL2 context ("WebGL2 is not available"), or when a WebGL
    /// object of the globe, the sky or the raster pass cannot be created or one of their shaders fails to compile
    #[wasm_bindgen(constructor)]
    pub fn new(
        canvas: &web_sys::HtmlCanvasElement,
        #[wasm_bindgen(unchecked_param_type = "() => void")] redraw: js_sys::Function,
        antialias: Option<bool>,
    ) -> Result<Engine, JsValue> {
        let attributes = web_sys::WebGlContextAttributes::new();

        attributes.set_alpha(false);
        // Each pixel blended once a sample: on an integrated GPU, wide translucent layers (a network's halo) cost four
        // times as much, which lines and halos antialiased in their shaders do not need
        attributes.set_antialias(antialias.unwrap_or(true));
        attributes.set_depth(true);
        // 3D Tiles: parents standing in for loading children only fill the pixels no finer tile covers
        attributes.set_stencil(true);
        attributes.set_power_preference(web_sys::WebGlPowerPreference::HighPerformance);

        let context = canvas
            .get_context_with_context_options("webgl2", &attributes)?
            .ok_or("WebGL2 is not available")?
            .dyn_into::<web_sys::WebGl2RenderingContext>()?;
        // The raw context too: decoded tiles are uploaded straight from JavaScript typed arrays
        let raw = context.clone();
        let gl = crate::render::gl::context(context)?;
        let redraw: Rc<dyn Fn()> = Rc::new(move || {
            let _ = redraw.call0(&JsValue::NULL);
        });
        // What was created is deleted again if a step fails
        let grid = Grid::new(&gl)?;
        let globe = GlobeBase::new(&gl, &grid).inspect_err(|_| grid.delete(&gl))?;
        let raster_pass = RasterPass::new(&gl, &grid).inspect_err(|_| {
            globe.delete(&gl);
            grid.delete(&gl);
        })?;
        let sky = Sky::new(&gl).inspect_err(|_| {
            raster_pass.delete(&gl);
            globe.delete(&gl);
            grid.delete(&gl);
        })?;

        Ok(Self {
            gl,
            raw,
            loader: None,
            camera: Camera::new(2.424_573, 48.845_726, 13.0),
            pixel_ratio: 1.0,
            layers: Vec::new(),
            next_id: 1,
            frame: 0,
            redraw,
            background: [0.95, 0.95, 0.94],
            grid,
            globe,
            sky,
            raster_pass,
            terrain: None,
            last_camera: [0; 5],
            moved_at: 0.0,
            preload: None,
            preload_generation: 0,
            pick_target: None,
            viewshed: None,
            shadows: None,
            surface: None,
            swipe: None,
            #[cfg(feature = "gpu-timing")]
            gpu_timing: None,
            #[cfg(feature = "tiles3d")]
            panorama: None,
            async_pick: None,
            loading: Loading::IMMEDIATE,
            drawn: None,
            grab: None,
            pivot: None,
            glyphs: None,
            icons: None,
            control: Control::App,
            relief_followed: 0,
            surface_ground: None,
            label_grid: None,
            placed_at: f64::NEG_INFINITY,
            ground_depth: std::cell::RefCell::default(),
            scene_depth: std::cell::RefCell::default(),
        })
    }

    /// Viewport in CSS pixels and device pixel ratio
    pub fn resize(&mut self, width: f64, height: f64, pixel_ratio: f64) {
        // A size that is not a number keeps the last one
        if width.is_finite() && height.is_finite() {
            self.camera.width = width.max(1.0);
            self.camera.height = height.max(1.0);
        }

        if pixel_ratio.is_finite() && pixel_ratio > 0.0 {
            self.pixel_ratio = pixel_ratio;
        }
    }

    /// Tile counters of the raster layers, for diagnostics
    #[must_use]
    #[wasm_bindgen(unchecked_return_type = "RasterLayerStats[]")]
    pub fn stats(&self) -> js_sys::Array {
        // The relief comes last, with id 0
        let terrain = self.terrain.as_ref().map(|(source, _)| (0, source));

        self.layers
            .iter()
            .filter_map(|(id, slot)| match slot {
                Slot::Raster(layer) => Some((*id, layer.as_ref())),
                Slot::Layer(_) => None,
            })
            .chain(terrain)
            .map(|(id, layer)| {
                let s = layer.stats;

                js::object(&[
                    ("id", id.into()),
                    ("drawn", s.drawn.into()),
                    ("loaded", s.loaded.into()),
                    ("inFlight", s.in_flight.into()),
                    ("queued", s.queued.into()),
                    ("standIns", s.stand_ins.into()),
                    ("cooling", s.cooling.into()),
                    ("missing", s.missing.into()),
                ])
            })
            .collect()
    }

    /// Tiles a raster layer wants for the view of the last frame, three numbers per tile (z, x, y), the nearest to
    /// the eye first: the level each area of the ground is drawn at, for the labels of a vector style to follow it
    #[must_use]
    #[wasm_bindgen(js_name = wantedTiles)]
    pub fn wanted_tiles(&self, id: u32) -> Vec<u32> {
        match self.layers.iter().find(|(i, _)| *i == id) {
            Some((_, Slot::Raster(layer))) => layer.wanted().flat_map(|t| [u32::from(t.z), t.x, t.y]).collect(),
            _ => Vec::new(),
        }
    }

    /// Vector tiles (512 CSS pixels across at their level, as `MapLibre`'s) for the view of the last frame (else the
    /// camera's), levels `min_z` to `max_z`, three numbers per tile (z, x, y), the nearest to the eye first: what a
    /// vector tile layer draws (`addVectorTiles`), coarser far away in a tilted view as the raster layers, and no
    /// farther than `reach` times the screen center's distance (infinite: to the horizon)
    #[must_use]
    #[wasm_bindgen(js_name = vectorTilesInView)]
    pub fn vector_tiles_in_view(&self, min_z: u8, max_z: u8, reach: f64) -> Vec<u32> {
        let view = self.drawn.clone().unwrap_or_else(|| self.camera.view());
        let mut tiles =
            geo::view::tiles::select_within(&view, min_z, max_z, 2.0 * crate::render::raster::TILE_PX, reach);

        tiles.sort_by(|a, b| a.priority.total_cmp(&b.priority));
        tiles
            .into_iter()
            .flat_map(|t| [u32::from(t.tile.z), t.tile.x, t.tile.y])
            .collect()
    }

    /// Model-view-projection matrix (16 numbers, column-major) of the local frame at a longitude, latitude (degrees)
    /// and altitude (metres), x east, y north, z up, in metres, for the last frame drawn (else the camera): the 3D
    /// overlays of the page (`Panel`) placed with it after each frame
    #[wasm_bindgen(js_name = localMatrix)]
    #[must_use]
    pub fn local_matrix(&self, lon: f64, lat: f64, altitude: f64) -> Vec<f32> {
        let view = self.drawn.clone().unwrap_or_else(|| self.camera.view());

        (view.view_proj * view.enu_matrix(glam::DVec3::new(lon, lat, altitude)))
            .to_cols_array()
            .map(|v| v as f32)
            .to_vec()
    }

    /// Height of the RAF20 geoid above the ellipsoid at a position (metres; 0 away from mainland France): what raises
    /// the altitudes (NGF-IGN69) of a source onto the IGN relief
    #[must_use]
    #[wasm_bindgen(js_name = geoidHeight)]
    pub fn geoid_height(lon: f64, lat: f64) -> f64 {
        geo::body::geoid::height(lon, lat)
    }

    /// Altitude of the relief at a position (metres, exaggeration included), from the copy of its tiles kept on the
    /// CPU (as coarse as the tiles loaded there); undefined without relief or where none is loaded
    #[must_use]
    #[wasm_bindgen(js_name = elevationAt)]
    pub fn elevation_at(&self, lon: f64, lat: f64) -> Option<f64> {
        if !lon.is_finite() || !lat.is_finite() {
            return None;
        }

        ground_elevation(self.terrain.as_ref(), geo::view::camera::mercator(lon, lat))
    }

    /// Raster tiles in Web Mercator; `url` holds {z}, {x} and {y}. `size`: side of the tiles' textures (256 by
    /// default); `loader`: draws each tile instead of fetching `url`, `(z, x, y, signal) => Promise<ImageBitmap |
    /// null>`, an image of `size` × `size` (null: nothing there); `ground: false`: draped on 3D layers only
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the texture holding the layer's tiles cannot be created
    #[wasm_bindgen(js_name = addRaster)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn add_raster(
        &mut self,
        url: String,
        min_z: u8,
        max_z: u8,
        opacity: f32,
        saturation: f32,
        size: Option<i32>,
        #[wasm_bindgen(
            unchecked_param_type = "((z: number, x: number, y: number, signal: AbortSignal) => Promise<ImageBitmap | null>) | undefined"
        )]
        loader: Option<js_sys::Function>,
        ground: Option<bool>,
    ) -> Result<u32, JsValue> {
        let layer = RasterSource::new(
            &self.gl,
            RasterOptions {
                url,
                min_z,
                max_z,
                opacity,
                saturation,
                ground: ground.unwrap_or(true),
                elevation: false,
                body: self.body(),
                geoid: false,
                size: size.unwrap_or(256).clamp(16, 1024),
                loader,
            },
        )?;

        Ok(self.push(Slot::Raster(Box::new(layer))))
    }

    /// Opacity and saturation (0-1) of a raster layer; nothing for another id
    #[wasm_bindgen(js_name = setRasterStyle)]
    pub fn set_raster_style(&mut self, id: u32, opacity: f32, saturation: f32) {
        if let Some(Slot::Raster(layer)) = self.slot(id) {
            layer.options.opacity = opacity;
            layer.options.saturation = saturation;
        }
    }

    /// Removes a layer and frees its GPU objects; the other layers forget it (a layer that referred to it)
    #[wasm_bindgen(js_name = removeLayer)]
    pub fn remove_layer(&mut self, id: u32) {
        if let Some(index) = self.layers.iter().position(|(i, _)| *i == id) {
            match self.layers.remove(index).1 {
                Slot::Raster(layer) => layer.delete(&self.gl),
                Slot::Layer(mut layer) => layer.delete(&self.gl),
            }

            for (_, slot) in &mut self.layers {
                if let Slot::Layer(layer) = slot {
                    layer.forget(id);
                }
            }
        }
    }

    /// Moves a layer to a drawing position (0 = bottom)
    #[wasm_bindgen(js_name = moveLayer)]
    pub fn move_layer(&mut self, id: u32, index: usize) {
        if let Some(from) = self.layers.iter().position(|(i, _)| *i == id) {
            let layer = self.layers.remove(from);

            self.layers.insert(index.min(self.layers.len()), layer);
        }
    }
}

impl Engine {
    /// The body the map is drawn on
    pub(crate) fn body(&self) -> geo::body::geodesy::Body {
        self.camera.body
    }

    /// Adds a layer on top; returns its id
    pub(crate) fn add_layer(&mut self, layer: Box<dyn Layer>) -> u32 {
        self.push(Slot::Layer(layer))
    }

    /// The layer of this id if it is a `T`, with the context to update it
    pub(crate) fn layer_mut<T: Layer>(&mut self, id: u32) -> Option<(&mut T, &glow::Context)> {
        let Some((_, Slot::Layer(layer))) = self.layers.iter_mut().find(|(i, _)| *i == id) else {
            return None;
        };
        let layer: &mut dyn Any = layer.as_mut();

        Some((layer.downcast_mut()?, &self.gl))
    }

    /// The layer of this id if it is a `T`
    pub(crate) fn layer<T: Layer>(&self, id: u32) -> Option<&T> {
        match self.layers.iter().find(|(i, _)| *i == id) {
            Some((_, Slot::Layer(layer))) => (layer.as_ref() as &dyn Any).downcast_ref(),
            _ => None,
        }
    }

    /// Adds a slot on top under a new id, returned
    fn push(&mut self, slot: Slot) -> u32 {
        let id = self.next_id;

        self.next_id += 1;
        self.layers.push((id, slot));

        id
    }

    /// The slot of this id
    fn slot(&mut self, id: u32) -> Option<&mut Slot> {
        self.layers.iter_mut().find(|(i, _)| *i == id).map(|(_, slot)| slot)
    }
}

impl Drop for Engine {
    /// Frees every GPU object of the engine and its layers (`free()` from JavaScript): deleting on a lost context is
    /// harmless. The downloads stop as the sources drop
    fn drop(&mut self) {
        // The timer queries not read yet
        #[cfg(feature = "gpu-timing")]
        self.set_gpu_timing(false);

        let gl = &self.gl;

        for (_, slot) in self.layers.drain(..) {
            match slot {
                Slot::Raster(layer) => layer.delete(gl),
                Slot::Layer(mut layer) => layer.delete(gl),
            }
        }
        if let Some((terrain, _)) = self.terrain.take() {
            terrain.delete(gl);
        }
        self.raster_pass.delete(gl);
        self.ground_depth.borrow_mut().0.delete(gl);
        self.scene_depth.borrow_mut().0.delete(gl);
        self.globe.delete(gl);
        self.sky.delete(gl);
        self.grid.delete(gl);

        // SAFETY: objects owned by the engine, not used afterwards
        unsafe {
            if let Some(target) = self.pick_target.take() {
                target.delete(gl);
            }
            if let Some(mut shadows) = self.shadows.take() {
                shadows.delete(gl);
            }
            if let Some(mut viewshed) = self.viewshed.take() {
                viewshed.delete(gl);
            }
            if let Some(mut probe) = self.surface.take() {
                probe.delete(gl);
            }
            #[cfg(feature = "tiles3d")]
            if let Some(mut panorama) = self.panorama.take() {
                panorama.delete(gl);
            }
            if let Some(mut pick) = self.async_pick.take() {
                pick.delete(gl);
            }
            if let Some(atlas) = self.glyphs.take() {
                gl.delete_texture(atlas.texture);
            }

            if let Some(atlas) = self.icons.take() {
                gl.delete_texture(atlas.texture);
            }
        }
    }
}

/// Altitude of the relief at a Mercator point (metres, exaggeration included), from the coarse copy kept on the CPU:
/// what the camera orbits; None without relief or before its tiles
fn ground_elevation(terrain: Option<&(RasterSource, f32)>, m: DVec2) -> Option<f64> {
    let (source, exaggeration) = terrain?;

    source.altitude(m).map(|h| h * f64::from(*exaggeration))
}
