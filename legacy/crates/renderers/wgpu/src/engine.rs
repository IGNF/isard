//! The engine exported to JavaScript: made asynchronously (the device), then the camera and its interactions, the
//! settings and the frame loop. Grouped by concern: the camera in `camera`, the settings in `settings`, the frame loop
//! in `frame`, the sun's shadows and the night in `scene`, what is under the pointer in `picking`, the analyses in
//! `analysis`, the images and videos in the scene in `imagery`; here the engine itself.

mod camera;
mod frame;
mod imagery;
#[cfg(not(target_arch = "wasm32"))]
mod native;
mod picking;
pub(crate) mod scene;
mod settings;
mod timing;
mod visibility;
#[cfg(target_arch = "wasm32")]
mod xr;

pub use picking::pick::PickAnswer;

use crate::render::Shared;
use crate::render::layers::raster::{RasterLayer, RasterPass};
use crate::render::shared::grid::Grid;
use crate::render::shared::view::ViewBinding;
use glam::DVec2;
use isard_graphic_engine::renderer::draping::{AltitudeRange, Cut};
use isard_graphic_engine::renderer::frame::nodes::Renderer;
use isard_layers::relief::encodings::Encoding;
use isard_layers::xyz::layer::RasterOptions;
use isard_layers::xyz::mask::DataMask;
use isard_layers::xyz::mask::Mask;
use isard_map::camera::View;
use isard_map::map::layer::Layer;
use isard_map::map::layers::Rank;
use isard_rhi::wgpu::device::Device;
use isard_rhi::wgpu::frame::Wgpu;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

// The camera and what its methods take are declared once in `isard_map::navigation::api` (an IFC model's summary in
// `isard_layers::city::models::api`, a point cloud's files in `isard_layers::lidar::api`), written by `bun run api`
// into the SDK's `types.api.ts` next to this module's folder (`src/wasm/`, `dist/wasm/`), exported again from here
#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
import type { AnimationOptions, Camera, FirstPersonView, FitBoundsOptions, FitBox, FlyToOptions, IfcElement, IfcSummary, PointCloudFiles, PointCloudFilesSource } from '../types.api.js';
export type { AnimationOptions, Camera, FirstPersonView, FitBoundsOptions, FitBox, FlyToOptions, IfcElement, IfcSummary, PointCloudFiles, PointCloudFilesSource };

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

/// The raster layer `layer` is, when it is one (`isard_layers::xyz::layer::as_raster`)
pub(crate) fn as_raster(layer: &dyn Layer) -> Option<&RasterLayer> {
    isard_layers::xyz::layer::as_raster(layer)
}

/// The raster layer `layer` is, when it is one, to change
pub(crate) fn as_raster_mut(layer: &mut dyn Layer) -> Option<&mut RasterLayer> {
    isard_layers::xyz::layer::as_raster_mut(layer)
}

/// The engine's ground (`isard_map::ground::relief_ground`), borrowing only the field it reads: the camera's state
/// (`nav`) stays free to move by it
macro_rules! ground {
    ($engine:expr) => {
        isard_map::ground::relief_ground(&$engine.map.map.terrain)
    };
}
pub(in crate::engine) use ground;

/// A map on one canvas: its device, its camera, what it draws. Draws only when `render` is called (the JavaScript
/// side calls it after `redraw` asks for a frame)
#[wasm_bindgen]
pub struct Engine {
    /// The map and what its layers share (`isard_layers::layered_map::LayeredMap`): its camera, its layers, its relief, its budgets
    pub(crate) map: isard_layers::layered_map::LayeredMap<dyn Layer, crate::host::Platform>,
    /// What the engine keeps of each model layer's file, by the layer's id (`render::layers::models::ModelSource`)
    pub(crate) model_sources: Vec<(u32, crate::render::layers::models::ModelSource)>,
    /// wgpu as the renderer draws on it: the device, its memory, its pipelines
    pub(crate) wgpu: Wgpu,
    /// Draws the frame's nodes (`frame::draw_frame`)
    renderer: RefCell<Renderer<Wgpu>>,
    /// The groups of the views the engine's own layers draw with (`frame::own_view_group`), by their uniforms
    own_view_groups: RefCell<Vec<(isard_rhi::memory::Object, wgpu::BindGroup)>>,
    pixel_ratio: f64,
    /// Asks the page for a new frame (the `redraw` callback of `create`)
    pub(crate) redraw: Rc<dyn Fn()>,
    /// Pool of decoding workers for 3D Tiles (`load`, `abort`), set by the JavaScript side
    #[cfg(target_arch = "wasm32")]
    pub(crate) loader: Option<JsValue>,
    /// The files being read into grids for the page (`readGrids`), shared with their signals' abort
    #[cfg(target_arch = "wasm32")]
    pub(crate) grid_reads: Rc<RefCell<crate::render::layers::grids::GridReads>>,
    /// When the frame asked for later is due (ms, the host's clock; infinite: none asked): the vector tiles'
    /// streaming's, a street wind square's retry (`wake_at`)
    pub(crate) vector_wake: Rc<std::cell::Cell<f64>>,
    /// The picking pass's target, its requests (`pick`)
    picking: picking::pick::Picking,
    /// The sun's shadows and the night (`setSun`), and the sun's view of the frame
    scene: Option<scene::Scene>,
    sun_view: Option<View>,
    /// The frame graph's targets (`isard_graphic_engine::renderer::frame::Targets`): the sun's map with a sun, the camera's depth for
    /// its readers
    targets: isard_graphic_engine::renderer::frame::Targets,
    /// The solid scene's depth from the camera (the views on `targets`'), drawn before the frame's pass for the shadows
    /// and for the layers asking for it (`Layer::wants_scene_depth`)
    scene_depth: Option<scene::SceneDepth>,
    /// The relief's ground alone from the camera, for the layers asking for it (`Layer::wants_ground_depth`)
    ground_depth: Option<scene::SceneDepth>,
    /// Layers shown on one side of a vertical line only (`setSwipe`)
    swipe: Option<Swipe>,
    /// The copies of the scene's depth read back, what is under a screen point (`surface`)
    depth_copy: RefCell<Option<isard_graphic_engine::renderer::depth_copy::DepthCopy<View>>>,
    /// The panorama the page set and the projectors' depth (`setPanorama`); the videos and photos in the scene are
    /// layers (`addSceneImage`)
    imagery: imagery::Imagery,
    /// Images copied into textures since the last frame, closed once it is submitted (the copies read them then)
    copied_images: Vec<crate::host::Image>,
    /// The probes looking down at a position (`surfaceAt`, the floor a camera without relief settles on)
    probe: Option<isard_analysis::visibility::probe::Probe>,
    /// The feature layers' styles evaluated feature by feature, by layer and batch (`styleFeatures`)
    pub(crate) feature_styles:
        std::collections::HashMap<(u32, Option<u32>), isard_layers::feature_layers::style::StyledFeatures>,
    /// What wgpu draws the probes into, made with the first
    /// What the probes are drawn into: the solid scene's depth packed in a color, and its depth
    probe_target: Option<(isard_rhi::memory::Image, isard_rhi::memory::Image)>,
    background: [f32; 3],
    /// The tile mesh shared by the ground and the globe base
    grid: Grid,
    /// Space behind the globe, the plane's sky, the globe's sphere and its caps
    backdrop: isard_layers::backdrop::Backdrop,
    /// The frame's view as the ground and the layers read it
    view_binding: ViewBinding,
    /// The page's effects over the frame (`addEffect`), and whether the WGSL of each compiled, by its id
    effects: isard_graphic_engine::renderer::effects::Effects,
    effects_compiled: Vec<(u32, Rc<Cell<bool>>)>,
    /// What the layers over the ground share: their groups' layouts, their pipelines
    pub(crate) shared: Rc<Shared>,
    /// The labels' placement, kept from frame to frame
    placement: isard_layers::labels::placing::Placement,
    raster_pass: RasterPass,
    /// What an immersive session draws with, once one has drawn (`xr`)
    #[cfg(target_arch = "wasm32")]
    xr: Option<xr::Xr>,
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

        descriptor.backends = wgpu::Backends::BROWSER_WEBGPU;

        let instance = wgpu::Instance::new(descriptor);
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(crate::js::thrown)?;
        // WebGPU's storage buffers and compute too (the projection of the 3D Tiles' splats)
        let limits = wgpu::Limits::downlevel_defaults();
        let gpu = Device::new(
            &instance,
            Some(surface),
            size,
            (antialias.unwrap_or(true), limits),
            isard_system::platform::error,
        )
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
    pub(crate) fn with_gpu(gpu: Device, redraw: Rc<dyn Fn()>) -> Self {
        let target = (gpu.config.format, gpu.samples);
        let float_targets = gpu.float_targets;
        let wgpu = Wgpu::new(gpu).unwrap_or_else(|e| unreachable!("wgpu reports its errors itself: {e}"));
        let device = &wgpu.device.device;
        let shared = Rc::new(Shared::new(
            device,
            wgpu.shared(),
            (target, float_targets),
            &crate::render::shared::view::view_layout(device),
        ));
        let view_binding = ViewBinding::new(&shared.memory);

        let grid = Grid::new(&shared.memory);

        Self {
            model_sources: Vec::new(),
            map: isard_layers::layered_map::LayeredMap {
                map: isard_map::map::Map {
                    ground: isard_graphic_engine::renderer::ground::Ground::new(grid.scene()),
                    ..Default::default()
                },
                ..isard_layers::layered_map::LayeredMap::default()
            },
            raster_pass: RasterPass::new(&shared),
            backdrop: isard_layers::backdrop::Backdrop::new(&*shared.memory, grid.scene()),
            grid,
            effects: isard_graphic_engine::renderer::effects::Effects::new(&*shared.memory),
            effects_compiled: Vec::new(),
            shared,
            placement: isard_layers::labels::placing::Placement::default(),
            view_binding,
            #[cfg(target_arch = "wasm32")]
            xr: None,
            wgpu,
            renderer: RefCell::default(),
            own_view_groups: RefCell::default(),
            pixel_ratio: 1.0,
            redraw,
            #[cfg(target_arch = "wasm32")]
            loader: None,
            #[cfg(target_arch = "wasm32")]
            grid_reads: Rc::default(),
            vector_wake: Rc::new(std::cell::Cell::new(f64::INFINITY)),
            picking: picking::pick::Picking::default(),
            scene: None,
            sun_view: None,
            targets: isard_graphic_engine::renderer::frame::Targets::default(),
            scene_depth: None,
            ground_depth: None,
            swipe: None,
            depth_copy: RefCell::default(),
            probe: None,
            feature_styles: std::collections::HashMap::new(),
            probe_target: None,
            imagery: imagery::Imagery::default(),
            copied_images: Vec::new(),
            background: [0.95, 0.95, 0.94],
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// The backend drawing: "browserwebgpu" or "gl"
    #[must_use]
    pub fn backend(&self) -> String {
        self.wgpu.device.backend.clone()
    }

    /// Viewport in CSS pixels and device pixel ratio
    pub fn resize(&mut self, width: f64, height: f64, pixel_ratio: f64) {
        // A size that is not a number keeps the last one
        if width.is_finite() && height.is_finite() {
            self.map.map.nav.camera.width = width.max(1.0);
            self.map.map.nav.camera.height = height.max(1.0);
        }
        if pixel_ratio.is_finite() && pixel_ratio > 0.0 {
            self.pixel_ratio = pixel_ratio;
        }
    }

    /// The GPU memory the layers' tiles (3D Tiles, point clouds) and the rasters' pools may hold all together (bytes):
    /// past it the tiles drawn least recently are unloaded, whichever their layer. A raster's pool takes its memory
    /// when it is made: one made later takes the budget as it is then
    #[wasm_bindgen(js_name = setMemoryBudget)]
    pub fn set_memory_budget(&mut self, bytes: f64) {
        if bytes.is_finite() && bytes > 0.0 {
            self.map.map.memory_budget = bytes as usize;
            (self.redraw)();
        }
    }

    /// The GPU memory of the layers the budget counts (`setMemoryBudget`): two numbers a layer, its id and its bytes
    /// (a raster's pool, the tiles of a 3D Tiles layer, a point cloud or a vector tile layer), the relief last with id 0
    #[must_use]
    pub fn memory(&self) -> Vec<f64> {
        let terrain = self
            .map
            .map
            .terrain
            .as_ref()
            .map(|(source, _)| (0, source.pool_bytes()));

        self.map
            .map
            .layers
            .iter()
            .map(|(id, layer)| {
                (
                    *id,
                    as_raster(&**layer).map_or_else(|| layer.held(), RasterLayer::pool_bytes),
                )
            })
            .filter(|&(_, bytes)| bytes > 0)
            .chain(terrain)
            .flat_map(|(id, bytes)| [f64::from(id), bytes as f64])
            .collect()
    }

    /// Follows a WFS as the camera moves (`followWfs`, `isard_layers::feature_layers::follow`): the features of type
    /// `type_name` at `url` (a WFS 2.0 with GeoJSON output; undefined: the Géoplateforme's), in `srs_name` (undefined:
    /// EPSG:4326), `count` at most a tile, `params` added to each request (name, value, name, value…), by tiles of level
    /// `zoom`, `kept` tiles kept out of view (undefined: the follow's defaults). Its id, for `updateFollow`
    #[wasm_bindgen(js_name = addFollow)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the options of `followWfs`, each from JavaScript"
    )]
    pub fn add_follow(
        &mut self,
        url: Option<String>,
        type_name: String,
        srs_name: Option<String>,
        count: Option<u32>,
        params: Vec<String>,
        zoom: Option<u8>,
        kept: Option<u32>,
    ) -> u32 {
        use isard_layers::feature_layers::{follow, sources::wfs};

        let mut values = params.into_iter();
        let params = std::iter::from_fn(|| Some((values.next()?, values.next()?))).collect();
        let request = wfs::GetFeature {
            url: url.unwrap_or_else(|| wfs::GEOPLATEFORME.to_owned()),
            type_name,
            bounds: [0.0; 4],
            srs_name,
            count: count.unwrap_or(follow::COUNT),
            start: 0,
            params,
        };
        let kept = kept.map_or(follow::KEPT, |kept| kept as usize);

        self.map.follows.add(request, zoom.unwrap_or(follow::ZOOM), kept)
    }

    /// Brings follow `id`'s tiles to the view of the last frame: what the page downloads, cancels and drops; undefined
    /// for a follow stopped
    #[wasm_bindgen(js_name = updateFollow)]
    pub fn update_follow(&mut self, id: u32) -> Option<FollowAsks> {
        // The view of the last frame, or the camera's
        let nav = &self.map.map.nav;
        let view = nav.drawn.clone().unwrap_or_else(|| nav.camera.view());
        let now = isard_system::platform::now();
        let work = self.map.follows.update(id, &view, &nav.relief_tops, now)?;
        let (load, urls) = work.load.into_iter().unzip();

        Some(FollowAsks {
            load,
            urls,
            cancel: work.cancel,
            unload: work.unload,
            wake: work.wake,
        })
    }

    /// Follow `id`'s tiles the view shows, loaded (their nodes): those whose features the layer draws; undefined while
    /// the layer has them already (no other tile shown, no tile's features arrived or dropped since the last call)
    #[wasm_bindgen(js_name = followShown)]
    pub fn follow_shown(&mut self, id: u32) -> Option<Vec<u32>> {
        self.map.follows.take_shown(id)
    }

    /// Follow `id`'s tile `node` answered: arrived (`arrived`), or failed (asked again after a pause). True when it
    /// arrived and is still wanted; false for the page to drop its features
    #[wasm_bindgen(js_name = followAnswered)]
    pub fn follow_answered(&mut self, id: u32, node: u32, arrived: bool) -> bool {
        self.map
            .follows
            .answered(id, node, arrived, isard_system::platform::now())
    }

    /// Stops following `id`
    #[wasm_bindgen(js_name = removeFollow)]
    pub fn remove_follow(&mut self, id: u32) {
        self.map.follows.remove(id);
    }

    /// Model-view-projection matrix (16 numbers, column-major, WebGL's clip depth) of the local frame at a longitude,
    /// latitude (degrees) and altitude (metres), x east, y north, z up, in metres, for the last frame drawn (else the
    /// camera): the 3D overlays of the page (`Panel`) placed with it after each frame
    #[wasm_bindgen(js_name = localMatrix)]
    #[must_use]
    pub fn local_matrix(&self, lon: f64, lat: f64, altitude: f64) -> Vec<f32> {
        let view = self
            .map
            .map
            .nav
            .drawn
            .clone()
            .unwrap_or_else(|| self.map.map.nav.camera.view());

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

    /// `map.elevationAt`: the relief's altitude at a position (metres, exaggeration included), from the copy of its
    /// tiles kept on the CPU; undefined without relief or where none is loaded (`isard_map::map::Map::elevation_at`)
    #[must_use]
    #[wasm_bindgen(js_name = elevationAt)]
    pub fn elevation_at(&self, lon: f64, lat: f64) -> Option<f64> {
        self.map.map.elevation_at(lon, lat)
    }

    /// An effect over the frame (`render::effects`): WGSL defining `fn effect(p: vec2<f32>, uv: vec2<f32>) ->
    /// vec4<f32>`, at `order` among the others (the lower first), reading the scene's depth if `depth`, the features'
    /// ids if `ids` (the picking pass drawn over the canvas each frame); its id. One that
    /// does not compile is reported in the console and left out, one that does drawn once it has
    #[wasm_bindgen(js_name = addEffect)]
    pub fn add_effect(&mut self, wgsl: &str, order: f64, depth: bool, ids: bool) -> u32 {
        let memory = &*self.shared.memory;
        let id = self.effects.add(memory, wgsl, (order, depth, ids));
        // Its pipeline made by the renderer here, once, to know whether its WGSL compiles: one that does not is never
        // drawn
        let errors = memory.device().push_error_scope(wgpu::ErrorFilter::Validation);
        let made = self.renderer.get_mut().make_effect(&self.wgpu, id, wgsl);
        let compiled = Rc::new(Cell::new(false));
        let (done, redraw) = (compiled.clone(), self.redraw.clone());
        // Popped now, its answer awaited: the scopes are a stack, another pushed before the task ran would be on top
        let popped = errors.pop();

        if let Err(error) = made {
            isard_system::platform::error(&format!("isard: an effect does not compile: {error}"));

            return id;
        }

        isard_system::platform::spawn(async move {
            if let Some(error) = popped.await {
                isard_system::platform::error(&format!("isard: an effect does not compile: {error}"));
            } else {
                done.set(true);
                redraw();
            }
        });
        self.effects_compiled.push((id, compiled));

        id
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
        self.renderer.get_mut().forget_effect(id);
        self.effects_compiled.retain(|(of, _)| *of != id);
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

    /// A raster layer shown where another raster layer's tiles keep it (`raster`; none: everywhere), or a vector
    /// tile layer's polygons (its id as `raster`, that layer then drawn nowhere else), or `outside` them: where they are opaque, or with `range` where the altitudes their colors encode (`mapbox`: Terrain-RGB,
    /// else Terrarium) lie between its two numbers (metres, both kept). Cut as it is drawn into the ground's pages
    #[wasm_bindgen(js_name = setRasterDataMask)]
    pub fn set_raster_data_mask(
        &mut self,
        id: u32,
        raster: Option<u32>,
        outside: bool,
        range: Option<Vec<f64>>,
        mapbox: bool,
    ) {
        let encoding = if mapbox { Encoding::Mapbox } else { Encoding::Terrarium };
        let altitudes = range.and_then(|range| match range[..] {
            [min, max] => Some(AltitudeRange {
                weights: encoding.weights().map(|weight| weight as f32),
                range: [min as f32, max as f32],
            }),
            _ => None,
        });
        let mask = raster.filter(|&by| by != id).map(|by| DataMask {
            by,
            cut: Cut { outside, altitudes },
        });

        if let Some(layer) = self.raster_mut(id) {
            layer.set_data_mask(mask);
        }
    }

    /// A raster layer draped on the roofs, or all the faces, of a 3D Tiles layer, an extrusion layer, a vector tiles
    /// layer's buildings or a model layer (`raster` undefined: none), as Cesium's imagery on 3D Tiles: each point of a
    /// face takes the raster's color where it stands, its longitude and latitude whatever its height. The layer says
    /// itself whether a raster drapes on it (`Layer::set_drape`)
    #[wasm_bindgen(js_name = setDrape)]
    pub fn set_drape(&mut self, id: u32, raster: Option<u32>, all_faces: bool, opacity: f32) {
        let drape = raster.map(|raster| isard_graphic_engine::renderer::overlay::DrapeStyle {
            raster,
            all_faces,
            opacity: opacity.clamp(0.0, 1.0),
        });

        if let Some((_, layer)) = self.map.map.layers.iter_mut().find(|(i, _)| *i == id) {
            layer.set_drape(drape);
        }
    }

    /// Removes a layer and frees its GPU objects (as it drops)
    #[wasm_bindgen(js_name = removeLayer)]
    pub fn remove_layer(&mut self, id: u32) {
        self.map.model_files.cancel(id);
        self.model_sources.retain(|(layer, _)| *layer != id);
        self.map.map.layers.remove(id);
        self.feature_styles.retain(|&(layer, _), _| layer != id);
    }

    /// Puts the layers in the order of `ids` (bottom first): the order the page keeps across its engines
    /// (`MapModel`, the map module's); the layers not in it go on top
    #[wasm_bindgen(js_name = setLayerOrder)]
    pub fn set_layer_order(&mut self, ids: &[u32]) {
        self.map.map.layers.reorder(ids);
    }
}

impl Engine {
    /// Keeps layer `id` over the layers added after it, under the application's labels (a basemap's labels): the
    /// native application's, whose engine is never made again (the page keeps its order in `MapModel`)
    pub fn keep_layer_on_top(&mut self, id: u32) {
        self.map.map.layers.set_rank(id, Rank::KeptOnTop);
    }

    /// Adds a layer, under the layers kept on top (`keep_layer_on_top`); returns its id
    pub(crate) fn add_layer(&mut self, layer: Box<dyn Layer>) -> u32 {
        self.push(layer)
    }

    /// The layer of this id if it is a `T`
    pub(crate) fn layer<T: 'static>(&self, id: u32) -> Option<&T> {
        self.map.map.layers.scene_layer(id)
    }

    /// The layer of this id if it is a `T`
    pub(crate) fn layer_mut<T: 'static>(&mut self, id: u32) -> Option<&mut T> {
        self.map.map.layers.scene_layer_mut(id)
    }

    /// The raster layer of this id
    fn raster_mut(&mut self, id: u32) -> Option<&mut RasterLayer> {
        isard_layers::xyz::layer::raster_mut(&mut self.map.map.layers, id)
    }

    /// Adds a layer on top under a new id, returned
    fn push(&mut self, layer: Box<dyn Layer>) -> u32 {
        self.map.map.layers.add(layer)
    }

    /// The relief's altitude at a Mercator point (metres, exaggeration included), from the copy of its tiles kept on
    /// the CPU: what the camera orbits; None without relief or before its tiles
    fn relief_at(&self, m: DVec2) -> Option<f64> {
        self.map.map.relief_at(m)
    }

    /// The relief's altitude the camera asks of the engine (`isard_map::ground::Ground`)
    fn ground_view(&self) -> isard_map::ground::Exaggerated<'_> {
        ground!(self)
    }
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
        let terrain = self.map.map.terrain.as_ref().map(|(source, _)| (0, source));

        self.map
            .map
            .layers
            .iter()
            .filter_map(|(id, layer)| Some((*id, as_raster(&**layer)?)))
            .chain(terrain)
            .map(|(id, layer)| {
                let stats = layer.stats();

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

/// The exports taking the host's loaders and grids (`host::TileLoader`, `host::SourceGrid`): the page's functions in a browser,
/// the application's natively, where the methods are plain Rust
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Engine {
    /// Raster tiles in Web Mercator, or in another `grid`; `url` holds {z}, {x} and {y} (or `{bbox}`, `{width}`,
    /// `{height}` for a WMS: `isard_layers::xyz::template`), and `{time}` for a series, replaced by `time` (the time
    /// shown, as the server takes it: `isard_layers::xyz::template::at_time`). `min_z`, `max_z`: its zooms (default
    /// 0 and 19, or those its grid spans: `Grid::zooms`). `size`: side of the tiles' textures (256 by default);
    /// `loader`: draws each tile instead of fetching `url`, `(z, x, y, signal) => Promise<ImageBitmap |
    /// null>`, an image of `size` × `size` (null: nothing there); `ground: false`: draped on 3D layers only; `grid`: the grid its tiles are in where it is
    /// not Web Mercator's (`host::SourceGrid`), each Web Mercator tile and its polar caps planned from it, their source
    /// tiles fetched and drawn by the GPU; `blank`: the server's blank tiles, counted as no tile (three numbers each:
    /// byte length, high and low words of the FNV-1a 64 of the bytes)
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = addRaster))]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn add_raster(
        &mut self,
        url: String,
        time: Option<String>,
        min_z: Option<u8>,
        max_z: Option<u8>,
        opacity: f32,
        saturation: f32,
        size: Option<i32>,
        loader: Option<crate::host::TileLoader>,
        ground: Option<bool>,
        grid: Option<crate::host::SourceGrid>,
        blank: Option<Box<[u32]>>,
    ) -> u32 {
        use isard_layers::xyz::host::GivesGrid;

        let (grid, cog) = match grid.and_then(GivesGrid::grid) {
            Some(isard_layers::xyz::grid::GridSource::Known(grid)) => (Some(grid), None),
            Some(isard_layers::xyz::grid::GridSource::File(file)) => (None, Some(file)),
            None => (None, None),
        };
        let (grid_min, grid_max) = grid.as_ref().map_or((0, 19), |grid| grid.zooms());
        let mut layer = RasterLayer::new(
            &*self.shared.memory,
            RasterOptions {
                url: url_at_time(url, time),
                min_z: min_z.unwrap_or(grid_min),
                max_z: max_z.unwrap_or(grid_max),
                ground: ground.unwrap_or(true),
                relief: None,
                body: self.map.map.nav.camera.body,
                geoid: false,
                size: size.unwrap_or(256).clamp(16, 1024),
                loader,
                grid,
                cog,
                // Three numbers each: byte length, FNV-1a 64's high and low words
                blank: blank
                    .unwrap_or_default()
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|&[bytes, high, low]| (bytes, u64::from(high) << 32 | u64::from(low)))
                    .collect(),
            },
            isard_graphic_engine::renderer::ground::Look {
                opacity,
                saturation,
                clip: isard_layers::xyz::layer::UNCLIPPED,
            },
            self.redraw.clone(),
        );

        layer.set_caps(&*self.shared.memory, self.grid.scene());
        // The orthophotos' edges read by the decoding workers (`raster::blank`)
        #[cfg(target_arch = "wasm32")]
        layer.set_decoders(self.loader.clone());
        self.push(Box::new(layer))
    }

    /// Another URL (its `{time}` replaced by `time`, as `addRaster`'s) for a raster layer, and of its polar
    /// caps, its tiles and caps kept until replaced
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = setRasterSource))]
    pub fn set_raster_source(&mut self, id: u32, url: String, time: Option<String>) {
        let (shared, tiles) = (self.shared.clone(), self.grid.scene());

        if let Some(layer) = self.raster_mut(id) {
            layer.set_source(url_at_time(url, time));
            layer.set_caps(&*shared.memory, tiles);
        }
    }
}

/// A raster's URL at the time it shows: its template as it is when it does not follow the map's time
fn url_at_time(template: String, time: Option<String>) -> String {
    match time {
        Some(time) => isard_layers::xyz::template::at_time(&template, &time),
        None => template,
    }
}

/// What the page is asked to do for a WFS followed (`updateFollow`)
#[wasm_bindgen]
pub struct FollowAsks {
    /// The tiles to download (their nodes), the nearest first
    #[wasm_bindgen(getter_with_clone)]
    pub load: Vec<u32>,
    /// Their URLs
    #[wasm_bindgen(getter_with_clone)]
    pub urls: Vec<String>,
    /// The requests to cancel (by node): tiles left behind
    #[wasm_bindgen(getter_with_clone)]
    pub cancel: Vec<u32>,
    /// The tiles let go (by node): their features dropped
    #[wasm_bindgen(getter_with_clone)]
    pub unload: Vec<u32>,
    /// When to update again though the view does not move (ms, `performance.now()`'s clock): a request waiting its
    /// turn, a retry
    pub wake: Option<f64>,
}

/// Natively, the application loads a basemap's sprite at the screen's density
#[cfg(not(target_arch = "wasm32"))]
impl Engine {
    /// Device pixels per CSS pixel, as last given to `resize`
    #[must_use]
    pub fn pixel_ratio(&self) -> f64 {
        self.pixel_ratio
    }
}
