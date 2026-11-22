//! The engine exported to JavaScript: made asynchronously (the device), then the camera and its interactions, the
//! settings and the frame loop. Grouped by concern: the camera in `camera`, the settings in `settings`, the frame loop
//! in `frame`, the sun's shadows and the night in `scene`, what is under the pointer in `picking`, the analyses in
//! `analysis`, the images and videos in the scene in `media`; here the engine itself.

mod analysis;
mod camera;
mod frame;
mod media;
#[cfg(not(target_arch = "wasm32"))]
mod native;
mod picking;
pub(crate) mod scene;
mod settings;
mod timing;
#[cfg(target_arch = "wasm32")]
mod xr;

pub use frame::FramePass;
pub use picking::pick::PickAnswer;
pub use timing::PassTimes;

use crate::gpu::Gpu;
use crate::layer::{Layer, Loading};
use crate::render::Shared;
use crate::render::layers::raster::{RasterOptions, RasterPass, RasterSource};
use crate::render::layers::symbols::{GlyphAtlas, IconAtlas};
use crate::render::passes::backdrop::Backdrop;
use crate::render::shared::grid::Grid;
use crate::render::shared::view::ViewBinding;
use glam::DVec2;
use isard_core::raster::mask::Mask;
use isard_core::view::camera::{Camera, View};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// The GPU memory budget of a map until the page sets it (`setMemoryBudget`, bytes)
const MEMORY_BUDGET: usize = 1 << 30;
/// The budget of the tiles kept on the CPU as decoded until the page sets it (`setTilesCacheBudget`, bytes)
const CACHE_BUDGET: usize = 256 << 20;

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

/// A swipe: `layers` shown left of `x` (CSS pixels from the left of the canvas), or right of it; `others` on the
/// other side only
struct Swipe {
    x: f64,
    right: bool,
    layers: Vec<u32>,
    others: Vec<u32>,
}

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
        base: Option<(DVec2, f64, f64)>,
    },
}

/// A map on one canvas: its device, its camera, what it draws. Draws only when `render` is called (the JavaScript
/// side calls it after `redraw` asks for a frame)
#[wasm_bindgen]
pub struct Engine {
    pub(crate) gpu: Gpu,
    pub(crate) camera: Camera,
    pixel_ratio: f64,
    /// Asks the page for a new frame (the `redraw` callback of `create`)
    pub(crate) redraw: Rc<dyn Fn()>,
    /// Pool of decoding workers for 3D Tiles (`load`, `abort`), set by the JavaScript side
    #[cfg(target_arch = "wasm32")]
    pub(crate) loader: Option<JsValue>,
    /// The picking pass's target, its requests (`pick`)
    picking: picking::pick::Picking,
    /// The GPU time of the frame's parts, when profiling (`setGpuTiming`)
    timing: Option<timing::Timing>,
    /// The sun's shadows and the night (`setSun`), and the sun's view of the frame
    scene: Option<scene::Scene>,
    sun_view: Option<View>,
    /// The frame graph's targets (`isard_scene::graph::Targets`): the sun's map with a sun, the camera's depth for
    /// its readers
    targets: isard_scene::graph::Targets,
    /// The solid scene's depth from the camera (the views on `targets`'), drawn before the frame's pass for the shadows
    /// and for the layers asking for it (`Layer::wants_scene_depth`)
    scene_depth: Option<scene::SceneDepth>,
    /// The relief's ground alone from the camera, for the layers asking for it (`Layer::wants_ground_depth`)
    ground_depth: Option<scene::SceneDepth>,
    /// Layers shown on one side of a vertical line only (`setSwipe`)
    swipe: Option<Swipe>,
    /// The copies of the scene's depth read back, what is under a screen point (`surface`)
    depth_copy: RefCell<Option<picking::surface::DepthCopy>>,
    /// What can be seen from points (`setViewshed`)
    viewshed: Option<analysis::viewshed::Viewshed>,
    /// The volume cutting the 3D layers (`setClipVolume`)
    clip_volume: Option<isard_core::analysis::clip::ClipVolume>,
    /// A panorama's images projected onto the scene (`setPanorama`)
    panorama: Option<media::panorama::Panorama>,
    /// Cameras' images thrown onto the scene (`addProjector`)
    projectors: Option<media::projectors::Projectors>,
    /// Images laid on quads in space (`addQuad`)
    quads: Option<media::quads::Quads>,
    /// Lines of sight drawn (`setSightLines`)
    sights: Option<analysis::sights::Sights>,
    /// Images copied into textures since the last frame, closed once it is submitted (the copies read them then)
    copied_images: Vec<crate::host::Image>,
    /// The probes looking down at a position (`surfaceAt`, the floor a camera without relief settles on)
    probe: Option<picking::surface::Probe>,
    pub(crate) frame: u64,
    /// The GPU memory the layers' tiles and the rasters' pools may hold all together (`setMemoryBudget`), and what
    /// the tiles held after the last frame (`keep_to_budget`), bytes
    memory_budget: usize,
    /// The memory the 3D Tiles layers' tiles kept on the CPU as decoded may hold all together (`setTilesCacheBudget`)
    cache_budget: usize,
    tiles_held: usize,
    background: [f32; 3],
    /// The tile mesh shared by the ground and the globe base
    grid: Grid,
    /// Clears the frame's stencil (`FramePass`)
    stencil_clear: wgpu::RenderPipeline,
    /// Space behind the globe, the plane's sky, the globe's sphere and its caps
    backdrop: Backdrop,
    /// The frame's view as the ground and the layers read it
    view_binding: ViewBinding,
    /// The page's effects over the frame (`addEffect`)
    effects: crate::render::passes::effects::Effects,
    /// The pickable layers whose ids the effects read this frame (`pick_slots`)
    effect_slots: Vec<(u32, usize)>,
    /// The views of the copies of the world the frame draws besides (`View::copies`): their buffers and groups
    copy_views: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    /// What the layers over the ground share: their groups' layouts, their pipelines
    pub(crate) shared: Rc<Shared>,
    /// The glyph and icon atlases shared by the symbol layers (`setGlyphPages`, `setIconAtlas`)
    pub(crate) glyphs: Option<GlyphAtlas>,
    pub(crate) icons: Option<IconAtlas>,
    /// The collision grid the symbol layers share, kept from frame to frame, and when the labels were last placed in
    /// full (ms)
    label_grid: Option<isard_core::cartography::symbols::collision::Grid>,
    placed_at: f64,
    /// A placement of the labels worked out over several frames while the camera moves (`Engine::step_labels`)
    stepping: Option<frame::Stepping>,
    raster_pass: RasterPass,
    layers: Vec<(u32, Slot)>,
    next_id: u32,
    /// Relief under the raster layers: the elevation source and its vertical exaggeration
    terrain: Option<(RasterSource, f32)>,
    /// The relief's generation the camera last followed (`follow_relief`): finer relief arrived since asks a frame
    relief_followed: u64,
    /// Tiles were still loading in the last frame (`render`): the floor under the center measured again meanwhile
    /// (`surface_under_center`)
    tiles_loading: bool,
    /// The highest ground of the relief loaded per tile, what the tiles' selection lifts them to (`select_lifted`)
    relief_tops: isard_core::view::camera::ReliefTops,
    /// What an immersive session draws with, once one has drawn (`xr`)
    #[cfg(target_arch = "wasm32")]
    xr: Option<xr::Xr>,
    /// How tiles load and show
    loading: Loading,
    /// View of the last frame: what is on screen
    drawn: Option<View>,
    /// Destination of a camera flight, with a generation number
    preload: Option<(u64, Camera)>,
    preload_generation: u64,
    /// Last drag or zoom point (CSS pixels) and the altitude of the ground grabbed there (metres, exaggeration
    /// included): the next move from that point keeps the same ground point under the cursor
    grab: Option<(DVec2, f64)>,
    /// The point a drag turns the camera around (`setPivot`): Mercator, and its altitude (metres, exaggeration
    /// included); the center without one
    pivot: Option<(DVec2, f64)>,
    /// Who last placed the camera, which says how it follows finer relief (`follow_relief`)
    control: Control,
    /// What the camera's eye does not go through (`setCollisions`)
    collisions: camera::Collisions,
    /// The pitch and zoom the application set, where the collisions drew the frame with others (`keep_eye_clear`):
    /// given back at the next frame and read by `camera`, so that a camera set at each frame (`follow`) is the same
    /// again once nothing is in the way
    held: Option<(f64, f64)>,
    /// Camera of the last frame and when it last changed (ms)
    last_camera: [u64; 5],
    moved_at: f64,
}

/// The web adapter's constructor: the engine of a canvas
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// The engine of `canvas`, `redraw` called when it needs a new frame; `antialias`: the 3D multisampled (default
    /// true). Asynchronous: the device is asked for
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the canvas gives no device ("WebGPU is not available" through WebGPU)
    pub async fn create(
        canvas: web_sys::HtmlCanvasElement,
        #[wasm_bindgen(unchecked_param_type = "() => void")] redraw: js_sys::Function,
        antialias: Option<bool>,
    ) -> Result<Engine, JsValue> {
        let size = (canvas.width(), canvas.height());
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();

        descriptor.backends = if cfg!(feature = "webgl") {
            wgpu::Backends::GL
        } else {
            wgpu::Backends::BROWSER_WEBGPU
        };

        let instance = wgpu::Instance::new(descriptor);
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(crate::js::thrown)?;
        // WebGPU's storage buffers and compute too (the projection of the 3D Tiles' splats)
        let limits = if cfg!(feature = "webgl") {
            wgpu::Limits::downlevel_webgl2_defaults()
        } else {
            wgpu::Limits::downlevel_defaults()
        };
        let gpu = Gpu::new(&instance, Some(surface), size, (antialias.unwrap_or(true), limits))
            .await
            .map_err(|e| crate::js::thrown(format!("no device: {e}")))?;

        Ok(Self::with_gpu(
            gpu,
            Rc::new(move || {
                let _ = redraw.call0(&JsValue::NULL);
            }),
        ))
    }
}

impl Engine {
    /// The engine of a device, `redraw` called when it needs a new frame: its pipelines made, nothing on the map
    pub(crate) fn with_gpu(gpu: Gpu, redraw: Rc<dyn Fn()>) -> Self {
        let target = (gpu.config.format, gpu.samples);
        let view_binding = ViewBinding::new(&gpu.device);
        let shared = Rc::new(Shared::new(
            (&gpu.device, &gpu.queue),
            (target, gpu.float_targets),
            &view_binding.layout,
        ));

        let grid = Grid::new(&shared.memory);

        Self {
            raster_pass: RasterPass::new(&shared, grid.scene()),
            backdrop: Backdrop::new(&shared, grid.scene()),
            grid,
            stencil_clear: crate::render::stencil_clear(&gpu.device, target),
            effects: crate::render::passes::effects::Effects::new(&shared.memory),
            effect_slots: Vec::new(),
            shared,
            glyphs: None,
            icons: None,
            label_grid: None,
            placed_at: f64::NEG_INFINITY,
            stepping: None,
            copy_views: (0..4).map(|_| view_binding.separate_group(&gpu.device)).collect(),
            view_binding,
            layers: Vec::new(),
            next_id: 1,
            terrain: None,
            relief_followed: 0,
            tiles_loading: false,
            relief_tops: isard_core::view::camera::ReliefTops::default(),
            #[cfg(target_arch = "wasm32")]
            xr: None,
            loading: Loading::IMMEDIATE,
            drawn: None,
            gpu,
            camera: Camera::new(2.424_573, 48.845_726, 13.0),
            pixel_ratio: 1.0,
            redraw,
            #[cfg(target_arch = "wasm32")]
            loader: None,
            picking: picking::pick::Picking::default(),
            scene: None,
            sun_view: None,
            targets: isard_scene::graph::Targets::default(),
            scene_depth: None,
            ground_depth: None,
            swipe: None,
            depth_copy: RefCell::default(),
            probe: None,
            viewshed: None,
            clip_volume: None,
            panorama: None,
            projectors: None,
            quads: None,
            sights: None,
            copied_images: Vec::new(),
            timing: None,
            frame: 0,
            memory_budget: MEMORY_BUDGET,
            cache_budget: CACHE_BUDGET,
            tiles_held: 0,
            background: [0.95, 0.95, 0.94],
            preload: None,
            preload_generation: 0,
            grab: None,
            pivot: None,
            control: Control::App,
            collisions: camera::Collisions::default(),
            held: None,
            last_camera: [0; 5],
            // Still until the camera first moves
            moved_at: f64::NEG_INFINITY,
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// The backend drawing: "browserwebgpu" or "gl"
    #[must_use]
    pub fn backend(&self) -> String {
        self.gpu.backend.clone()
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

    /// Sets the memory the 3D Tiles layers' tiles kept on the CPU as decoded may hold all together (bytes): a tile
    /// unloaded from the GPU and seen again is uploaded from there, neither downloaded nor decoded again; 0, none kept
    #[wasm_bindgen(js_name = setTilesCacheBudget)]
    pub fn set_tiles_cache_budget(&mut self, bytes: f64) {
        if bytes.is_finite() && bytes >= 0.0 {
            self.cache_budget = bytes as usize;
            (self.redraw)();
        }
    }

    /// The GPU memory the layers' tiles (3D Tiles, point clouds) and the rasters' pools may hold all together (bytes):
    /// past it the tiles drawn least recently are unloaded, whichever their layer. A raster's pool takes its memory
    /// when it is made: one made later takes the budget as it is then
    #[wasm_bindgen(js_name = setMemoryBudget)]
    pub fn set_memory_budget(&mut self, bytes: f64) {
        if bytes.is_finite() && bytes > 0.0 {
            self.memory_budget = bytes as usize;
            (self.redraw)();
        }
    }

    /// The GPU memory of the layers the budget counts (`setMemoryBudget`): two numbers a layer, its id and its bytes
    /// (a raster's pool, the tiles of a 3D Tiles layer, a point cloud or a vector tile layer), the relief last with id 0
    #[must_use]
    pub fn memory(&self) -> Vec<f64> {
        let terrain = self.terrain.as_ref().map(|(source, _)| (0, source.pool_bytes()));

        self.layers
            .iter()
            .map(|(id, slot)| match slot {
                Slot::Raster(source) => (*id, source.pool_bytes()),
                Slot::Layer(layer) => (*id, layer.held()),
            })
            .filter(|&(_, bytes)| bytes > 0)
            .chain(terrain)
            .flat_map(|(id, bytes)| [f64::from(id), bytes as f64])
            .collect()
    }

    /// Tiles a raster layer wants for the view of the last frame, three numbers per tile (z, x, y), the nearest to
    /// the eye first: the level each area of the ground is drawn at, for the labels of a vector style to follow it
    #[must_use]
    #[wasm_bindgen(js_name = wantedTiles)]
    pub fn wanted_tiles(&self, id: u32) -> Vec<u32> {
        self.raster(id).map_or_else(Vec::new, |layer| {
            layer.wanted().flat_map(|t| [u32::from(t.z), t.x, t.y]).collect()
        })
    }

    /// Vector tiles (512 CSS pixels across at their level, as `MapLibre`'s) for the view of the last frame (else the
    /// camera's), levels `min_z` to `max_z`, three numbers per tile (z, x, y), the nearest to the eye first: what a
    /// vector tile layer draws, coarser far away in a tilted view as the raster layers, and no farther than `reach`
    /// times the screen center's distance (infinite: to the horizon). Held to the `previous` tiles (z, x, y), those
    /// of the last call: a tile split near its size stays split as the view moves a little
    #[must_use]
    #[wasm_bindgen(js_name = vectorTilesInView)]
    pub fn vector_tiles_in_view(&self, min_z: u8, max_z: u8, reach: f64, previous: &[u32]) -> Vec<u32> {
        let view = self.drawn.clone().unwrap_or_else(|| self.camera.view());
        let mut held = isard_core::view::tiles::Previous::default();

        held.hold(
            previous
                .as_chunks::<3>()
                .0
                .iter()
                .map(|&[z, x, y]| isard_core::view::tiles::TileId::new(z as u8, x, y)),
        );

        let mut tiles = isard_core::view::tiles::select_lifted(
            &view,
            (min_z, max_z),
            2.0 * isard_scene::ground::TILE_PX,
            reach,
            (&self.relief_tops, &held),
        );

        tiles.sort_by(|a, b| a.priority.total_cmp(&b.priority));
        tiles
            .into_iter()
            .flat_map(|t| [u32::from(t.tile.z), t.tile.x, t.tile.y])
            .collect()
    }

    /// Model-view-projection matrix (16 numbers, column-major, WebGL's clip depth) of the local frame at a longitude,
    /// latitude (degrees) and altitude (metres), x east, y north, z up, in metres, for the last frame drawn (else the
    /// camera): the 3D overlays of the page (`Panel`) placed with it after each frame
    #[wasm_bindgen(js_name = localMatrix)]
    #[must_use]
    pub fn local_matrix(&self, lon: f64, lat: f64, altitude: f64) -> Vec<f32> {
        let view = self.drawn.clone().unwrap_or_else(|| self.camera.view());

        (view.view_proj * view.enu_matrix(glam::DVec3::new(lon, lat, altitude)))
            .to_cols_array()
            .map(|v| v as f32)
            .to_vec()
    }

    /// Height of the French geoid above the ellipsoid at a position (metres; 0 away from France): what raises
    /// the altitudes (NGF-IGN69) of a source onto the IGN relief
    #[must_use]
    #[wasm_bindgen(js_name = geoidHeight)]
    pub fn geoid_height(lon: f64, lat: f64) -> f64 {
        isard_geodesy::geoid::height(lon, lat)
    }

    /// Altitude of the relief at a position (metres, exaggeration included), from the copy of its tiles kept on the
    /// CPU (as coarse as the tiles loaded there); undefined without relief or where none is loaded
    #[must_use]
    #[wasm_bindgen(js_name = elevationAt)]
    pub fn elevation_at(&self, lon: f64, lat: f64) -> Option<f64> {
        if !lon.is_finite() || !lat.is_finite() {
            return None;
        }

        self.relief_at(isard_core::view::camera::mercator(lon, lat))
    }

    /// An effect over the frame (`render::effects`): WGSL defining `fn effect(p: vec2<f32>, uv: vec2<f32>) ->
    /// vec4<f32>`, at `order` among the others (the lower first), reading the scene's depth if `depth`, the features'
    /// ids if `ids` (the picking pass drawn over the canvas each frame); its id. One that
    /// does not compile is reported in the console and left out, one that does drawn once it has
    #[wasm_bindgen(js_name = addEffect)]
    pub fn add_effect(&mut self, wgsl: &str, order: f64, depth: bool, ids: bool) -> u32 {
        let target = (&self.view_binding.layout, self.gpu.config.format);

        self.effects
            .add(&self.shared.memory, target, wgsl, (order, depth, ids), &self.redraw)
    }

    /// The numbers an effect's WGSL reads (`fx.values`: 48 at most, 12 vec4)
    #[wasm_bindgen(js_name = setEffectValues)]
    pub fn set_effect_values(&mut self, id: u32, values: &[f32]) {
        self.effects.set_values(id, values);
    }

    /// Shows or hides an effect
    #[wasm_bindgen(js_name = setEffectEnabled)]
    pub fn set_effect_enabled(&mut self, id: u32, enabled: bool) {
        self.effects.set_enabled(id, enabled);
    }

    /// Removes an effect
    #[wasm_bindgen(js_name = removeEffect)]
    pub fn remove_effect(&mut self, id: u32) {
        self.effects.remove(id);
    }

    /// Opacity and saturation (0-1) of a raster layer; nothing for another id
    #[wasm_bindgen(js_name = setRasterStyle)]
    pub fn set_raster_style(&mut self, id: u32, opacity: f32, saturation: f32) {
        if let Some(layer) = self.raster_mut(id) {
            layer.look_mut().opacity = opacity;
            layer.look_mut().saturation = saturation;
        }
    }

    /// A raster layer shown within polygons only, or `outside` them: `coordinates` in pairs, `lengths` the points of
    /// each ring, `rings` the rings of each polygon; none: everywhere
    #[wasm_bindgen(js_name = setRasterMask)]
    pub fn set_raster_mask(&mut self, id: u32, coordinates: &[f64], lengths: &[u32], rings: &[u32], outside: bool) {
        if let Some(layer) = self.raster_mut(id) {
            layer.set_mask((!lengths.is_empty()).then(|| Mask::new(coordinates, lengths, rings, outside)));
        }
    }

    /// Removes a layer and frees its GPU objects (as it drops)
    #[wasm_bindgen(js_name = removeLayer)]
    pub fn remove_layer(&mut self, id: u32) {
        self.layers.retain(|(i, _)| *i != id);
        for (_, slot) in &mut self.layers {
            if let Slot::Layer(layer) = slot {
                layer.forget(id);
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
    /// Adds a layer on top; returns its id
    pub(crate) fn add_layer(&mut self, layer: Box<dyn Layer>) -> u32 {
        self.push(Slot::Layer(layer))
    }

    /// The layer of this id if it is a `T`
    pub(crate) fn layer<T: Layer>(&self, id: u32) -> Option<&T> {
        let Some((_, Slot::Layer(layer))) = self.layers.iter().find(|(i, _)| *i == id) else {
            return None;
        };
        let layer: &dyn Any = layer.as_ref();

        layer.downcast_ref()
    }

    /// The layer of this id if it is a `T`
    pub(crate) fn layer_mut<T: Layer>(&mut self, id: u32) -> Option<&mut T> {
        let Some((_, Slot::Layer(layer))) = self.layers.iter_mut().find(|(i, _)| *i == id) else {
            return None;
        };
        let layer: &mut dyn Any = layer.as_mut();

        layer.downcast_mut()
    }

    /// The raster layer of this id
    fn raster(&self, id: u32) -> Option<&RasterSource> {
        match self.layers.iter().find(|(i, _)| *i == id) {
            Some((_, Slot::Raster(layer))) => Some(layer),
            _ => None,
        }
    }

    /// The raster layer of this id
    fn raster_mut(&mut self, id: u32) -> Option<&mut RasterSource> {
        match self.layers.iter_mut().find(|(i, _)| *i == id) {
            Some((_, Slot::Raster(layer))) => Some(layer),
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

    /// The relief's altitude at a Mercator point (metres, exaggeration included), from the copy of its tiles kept on
    /// the CPU: what the camera orbits; None without relief or before its tiles
    fn relief_at(&self, m: DVec2) -> Option<f64> {
        let (source, exaggeration) = self.terrain.as_ref()?;

        source.altitude(m).map(|h| h * f64::from(*exaggeration))
    }
}

/// Whether a buffer mapped to be read is (`map_to_read`): None until the GPU answers, then whether it could be. Shared
/// with the callback of the mapping, which a native backend may call from another thread
#[derive(Clone, Default)]
pub(crate) struct Mapped(std::sync::Arc<std::sync::atomic::AtomicU8>);

impl Mapped {
    /// Not mapped yet, mapped, or failed; and asked to be mapped, not answered yet
    const STATES: [Option<bool>; 3] = [None, Some(true), Some(false)];
    const ASKED: u8 = 3;

    /// Whether it was asked to be mapped and the GPU has not answered
    pub fn asked(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire) == Self::ASKED
    }

    /// Marks it asked to be mapped
    pub fn ask(&self) {
        self.0.store(Self::ASKED, std::sync::atomic::Ordering::Release);
    }

    /// None until the GPU answers, then whether the buffer could be mapped
    pub fn get(&self) -> Option<bool> {
        Self::STATES
            .get(usize::from(self.0.load(std::sync::atomic::Ordering::Acquire)))
            .copied()
            .flatten()
    }

    /// Sets the answer (None: not mapped yet)
    pub fn set(&self, mapped: Option<bool>) {
        let state = Self::STATES.iter().position(|&s| s == mapped).unwrap_or(0);

        self.0.store(state as u8, std::sync::atomic::Ordering::Release);
    }

    /// The answer, the flag set back to not mapped
    pub fn take(&self) -> Option<bool> {
        let state = self.0.swap(0, std::sync::atomic::Ordering::AcqRel);

        Self::STATES.get(usize::from(state)).copied().flatten()
    }
}

/// Maps `buffer` to be read, `mapped` set once done (to whether it could be)
pub(crate) fn map_to_read(buffer: &wgpu::Buffer, mapped: &Mapped) {
    let mapped = mapped.clone();

    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| mapped.set(Some(result.is_ok())));
}

/// The web adapter's exports returning JavaScript objects
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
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
                let stats = layer.stats;

                crate::js::object(&[
                    ("id", id.into()),
                    ("drawn", stats.drawn.into()),
                    ("loaded", stats.loaded.into()),
                    ("inFlight", stats.in_flight.into()),
                    ("queued", stats.queued.into()),
                    ("standIns", stats.stand_ins.into()),
                    ("cooling", stats.cooling.into()),
                    ("missing", stats.missing.into()),
                ])
            })
            .collect()
    }
}

/// The exports taking the host's loaders (`host::TileLoader`, `host::CapLoader`): the page's functions in a browser,
/// the application's natively, where the methods are plain Rust
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Engine {
    /// Raster tiles in Web Mercator; `url` holds {z}, {x} and {y}. `size`: side of the tiles' textures (256 by
    /// default); `loader`: draws each tile instead of fetching `url`, `(z, x, y, signal) => Promise<ImageBitmap |
    /// null>`, an image of `size` × `size` (null: nothing there); `ground: false`: draped on 3D layers only; `caps`:
    /// draws its polar caps, past Web Mercator's tiles, `(pole, size, signal) => Promise<ImageBitmap | null>` (`pole` 0
    /// the north, 1 the south: an azimuthal view of it to 85.05°, `size` pixels a side); `blank`: the server's blank
    /// tiles, counted as no tile (three numbers each: byte length, high and low words of the FNV-1a 64 of the bytes)
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = addRaster))]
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
        loader: Option<crate::host::TileLoader>,
        ground: Option<bool>,
        caps: Option<crate::host::CapLoader>,
        blank: Option<Box<[u32]>>,
    ) -> u32 {
        let mut layer = RasterSource::new(
            &self.shared.memory,
            RasterOptions {
                url,
                min_z,
                max_z,
                ground: ground.unwrap_or(true),
                elevation: false,
                body: self.camera.body,
                geoid: false,
                size: size.unwrap_or(256).clamp(16, 1024),
                loader,
                // Three numbers each: byte length, FNV-1a 64's high and low words
                blank: blank
                    .unwrap_or_default()
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|&[bytes, high, low]| (bytes, u64::from(high) << 32 | u64::from(low)))
                    .collect(),
            },
            isard_scene::ground::Look {
                opacity,
                saturation,
                clip: crate::render::layers::raster::UNCLIPPED,
            },
        );

        layer.set_caps(&self.gpu.device, caps);
        self.push(Slot::Raster(Box::new(layer)))
    }

    /// Another URL or loader for a raster layer, and of its polar caps, its tiles and caps kept until replaced
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = setRasterSource))]
    pub fn set_raster_source(
        &mut self,
        id: u32,
        url: String,
        loader: Option<crate::host::TileLoader>,
        caps: Option<crate::host::CapLoader>,
    ) {
        let device = self.gpu.device.clone();

        if let Some(layer) = self.raster_mut(id) {
            layer.set_source(url, loader);
            layer.set_caps(&device, caps);
        }
    }
}
