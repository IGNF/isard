//! The engine exported to JavaScript: made asynchronously (the device), then drawn frame after frame. Here the engine
//! itself and what every trade's exports share: the frame loop in `frame`, the sun's shadows and the night in `scene`,
//! the map's time given to its layers in `map_time`, what is under the pointer in `picking`, what the pipelines share
//! in `shared` and `view`, the page's task host in `tasks`. The exports of each trade are in the crate's module of its
//! name (`crate::cartography`, `crate::city`…), the camera's in `crate::camera`, the settings' in `crate::settings`.

mod frame;
mod map_time;
pub(crate) mod picking;
pub(crate) mod scene;
pub(crate) mod shared;
#[cfg(target_arch = "wasm32")]
pub(crate) mod tasks;
mod timing;
pub(crate) mod view;

pub use picking::pick::PickAnswer;

use crate::cartography::raster::{RasterLayer, as_raster};
use crate::engine::shared::Shared;
use isard_graphic_engine::renderer::ground::Grid;
use isard_map::map::layer::Layer;
use isard_rhi::wgpu::device::Device;
use isard_rhi::wgpu::frame::Wgpu;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

// The camera and what its methods take are declared once in `isard_map::navigation::api` (an IFC model's summary in
// `isard_layers::city::models::api`, a point cloud's files in `isard_layers::lidar::api`), written by `bun run api`
// into the SDK's `generated/types.ts` next to this module's folder (`src/generated/wasm/`, `dist/generated/wasm/`),
// exported again from here
#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
import type { AnimationOptions, AtmosphereOptions, Camera, CameraMove, CameraTarget, CelestialBody, ClipVolume, FirstPersonView, FitBoundsOptions, FitBox, FlyToOptions, Grid, IfcElement, IfcSummary, PointCloudFiles, PointCloudFilesSource } from '../types.js';
export type { AnimationOptions, Camera, FirstPersonView, FitBoundsOptions, FitBox, FlyToOptions, IfcElement, IfcSummary, PointCloudFiles, PointCloudFilesSource };
"#;

/// The engine's ground (`isard_map::ground::relief_ground`), borrowing only the field it reads: the camera's state
/// (`nav`) stays free to move by it
macro_rules! ground {
    ($engine:expr) => {
        isard_map::ground::relief_ground(&$engine.map_view.layered.map.terrain)
    };
}
pub(crate) use ground;

/// A map on one canvas: its device, its camera, what it draws. Draws only when `render` is called (the JavaScript
/// side calls it after `redraw` asks for a frame)
#[wasm_bindgen]
pub struct Engine {
    /// The map as the renderer shows it (`isard_layers::layered_map::view::MapView`): the map and what its layers
    /// share, the renderer, the backdrop, the frame graph's targets, the copy of the camera's depth, the labels'
    /// placement, the probes
    pub(crate) map_view: isard_layers::layered_map::view::MapView<Wgpu, crate::host::Platform>,
    /// What the engine keeps of each model layer's file, by the layer's id (`city::models::ModelSource`)
    pub(crate) model_sources: Vec<(u32, crate::city::models::ModelSource)>,
    /// wgpu as the renderer draws on it: the device, its memory, its pipelines
    pub(crate) wgpu: Wgpu,
    /// The groups of the views the engine's own layers draw with (`frame::own_view_group`), by their uniforms
    own_view_groups: RefCell<Vec<(isard_rhi::memory::Object, wgpu::BindGroup)>>,
    /// What the map's page reads for its raster layers and its relief (`setTileLoader`, `setArchiveReader`)
    #[cfg(target_arch = "wasm32")]
    pub(crate) decoders: crate::cartography::raster::browser::BrowserDecoders,
    /// The files being read into grids for the page (`readGrids`), shared with their signals' abort
    #[cfg(target_arch = "wasm32")]
    pub(crate) grid_reads: Rc<RefCell<crate::weather::grids::GridReads>>,
    /// When the next frame asked for though nothing changes is due, the earliest of them (ms, the host's clock;
    /// infinite: none asked; `ViewHost::wake_at`): for the vector tiles' streaming, a street wind square's retry, the
    /// copy of the depth of the view the camera stops on, a loading waiting for the camera to rest
    next_wake: Rc<Cell<f64>>,
    /// The picking pass's target, its requests (`pick`)
    pub(crate) picking: picking::pick::Picking,
    /// The solid scene's depth from the camera (the views on `targets`'), drawn before the frame's pass for the shadows
    /// and for the layers asking for it (`Layer::wants_scene_depth`)
    scene_depth: Option<scene::SceneDepth>,
    /// The depth texture the projectors' depths are drawn into, one after the other; the panoramas, videos and photos
    /// are layers
    pub(crate) imagery: crate::imagery::Imagery,
    /// Images copied into textures since the last frame, closed once it is submitted (the copies read them then)
    pub(crate) copied_images: Vec<crate::host::Image>,
    /// The feature layers' styles evaluated feature by feature, by layer and batch (`styleFeatures`)
    pub(crate) feature_styles:
        std::collections::HashMap<(u32, Option<u32>), isard_layers::feature_layers::style::StyledFeatures>,
    /// The operators of their expressions said unsupported, once each
    pub(crate) unsupported: std::collections::BTreeSet<String>,
    pub(crate) background: [f32; 3],
    /// The mesh every tile of the ground is drawn as, shared by the ground, the globe's base and the polar caps
    pub(crate) grid: Rc<Grid>,
    /// The page's effects over the frame (`addEffect`), and whether the WGSL of each compiled, by its id
    effects: isard_graphic_engine::renderer::effects::Effects,
    effects_compiled: Vec<(u32, Rc<Cell<bool>>)>,
    /// It was told that the map has too many layers for the effects to read their features' ids
    told_effects_without_ids: Cell<bool>,
    /// What the layers over the ground share: their groups' layouts, their pipelines
    pub(crate) shared: Rc<Shared>,
    /// What an immersive session draws with, once one has drawn (`xr`)
    #[cfg(target_arch = "wasm32")]
    pub(crate) xr: Option<crate::xr::Xr>,
}

/// The engine freed: its map destroyed, or its device lost. The device is its own (`create` asks for it, none is ever
/// given by the application), and goes with all that was made on it. In a browser a device only dropped keeps it all
/// until the garbage collector passes; natively it goes with its last handle
#[cfg(target_arch = "wasm32")]
impl Drop for Engine {
    fn drop(&mut self) {
        self.wgpu.device.device.destroy();
    }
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
    ) -> Result<Engine, crate::host::Error> {
        let size = (canvas.width(), canvas.height());
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();

        descriptor.backends = wgpu::Backends::BROWSER_WEBGPU;

        let instance = wgpu::Instance::new(descriptor);
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| e.to_string())?;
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
        .map_err(|e| format!("no device: {e}"))?;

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
        let float_targets = gpu.float_targets;
        let wgpu = Wgpu::new(gpu).unwrap_or_else(|e| unreachable!("wgpu reports its errors itself: {e}"));
        let device = &wgpu.device.device;
        let shared = Rc::new(Shared::new(
            wgpu.shared(),
            float_targets,
            &crate::engine::view::view_layout(device),
        ));

        let grid = Rc::new(Grid::new(&*shared.memory));

        Self {
            model_sources: Vec::new(),
            map_view: isard_layers::layered_map::view::MapView::new(
                isard_layers::layered_map::LayeredMap {
                    map: isard_map::map::Map {
                        ground: isard_graphic_engine::renderer::ground::Ground::new(grid.clone()),
                        ..Default::default()
                    },
                    ..isard_layers::layered_map::LayeredMap::default()
                },
                isard_layers::backdrop::Backdrop::new(&*shared.memory, grid.clone()),
                redraw,
            ),
            grid,
            effects: isard_graphic_engine::renderer::effects::Effects::new(&*shared.memory),
            effects_compiled: Vec::new(),
            told_effects_without_ids: Cell::new(false),
            shared,
            #[cfg(target_arch = "wasm32")]
            xr: None,
            wgpu,
            own_view_groups: RefCell::default(),
            #[cfg(target_arch = "wasm32")]
            decoders: crate::cartography::raster::browser::BrowserDecoders::default(),
            #[cfg(target_arch = "wasm32")]
            grid_reads: Rc::default(),
            next_wake: Rc::new(Cell::new(f64::INFINITY)),
            picking: picking::pick::Picking::default(),
            scene_depth: None,
            feature_styles: std::collections::HashMap::new(),
            unsupported: std::collections::BTreeSet::new(),
            imagery: crate::imagery::Imagery::default(),
            copied_images: Vec::new(),
            background: [0.95, 0.95, 0.94],
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// Viewport in CSS pixels and device pixel ratio, the ratio lowered where the canvas would pass the GPU's largest
    /// texture (a wall of screens): its targets are of the canvas's size
    pub fn resize(&mut self, width: f64, height: f64, pixel_ratio: f64) {
        // A size that is not a number keeps the last one
        if width.is_finite() && height.is_finite() {
            self.map_view.layered.map.nav.camera.width = width.max(1.0);
            self.map_view.layered.map.nav.camera.height = height.max(1.0);
        }
        if pixel_ratio.is_finite() && pixel_ratio > 0.0 {
            let camera = &self.map_view.layered.map.nav.camera;
            let most = f64::from(self.wgpu.device.device.limits().max_texture_dimension_2d);

            self.map_view.pixel_ratio = pixel_ratio.min(most / camera.width.max(camera.height));
        }
    }

    /// The GPU memory the layers' tiles (3D Tiles, point clouds) and the rasters' pools may hold all together (bytes):
    /// past it the tiles drawn least recently are unloaded, whichever their layer. A raster's pool takes its memory
    /// when it is made: one made later takes the budget as it is then
    #[wasm_bindgen(js_name = setMemoryBudget)]
    pub fn set_memory_budget(&mut self, bytes: f64) {
        if bytes.is_finite() && bytes > 0.0 {
            self.map_view.layered.map.memory_budget = bytes as usize;
            (self.map_view.redraw)();
        }
    }

    /// The GPU memory of the layers the budget counts (`setMemoryBudget`): two numbers a layer, its id and its bytes
    /// (a raster's pool, the tiles of a 3D Tiles layer, a point cloud or a vector tile layer), the relief last with id 0
    #[must_use]
    pub fn memory(&self) -> Vec<f64> {
        let terrain = self
            .map_view
            .layered
            .map
            .terrain
            .as_ref()
            .map(|(source, _)| (0, source.pool_bytes()));

        self.map_view
            .layered
            .map
            .layers
            .all()
            .map(|(id, layer)| {
                (
                    id,
                    as_raster(&**layer).map_or_else(|| layer.gpu_bytes(), RasterLayer::pool_bytes),
                )
            })
            .filter(|&(_, bytes)| bytes > 0)
            .chain(terrain)
            .flat_map(|(id, bytes)| [f64::from(id), bytes as f64])
            .collect()
    }

    /// Model-view-projection matrix (16 numbers, column-major, WebGL's clip depth) of the local frame at a longitude,
    /// latitude (degrees) and altitude (metres), x east, y north, z up, in metres, for the last frame drawn (else the
    /// camera): the 3D overlays of the page (`Panel`) placed with it after each frame
    #[wasm_bindgen(js_name = localMatrix)]
    #[must_use]
    pub fn local_matrix(&self, lon: f64, lat: f64, altitude: f64) -> Vec<f32> {
        let view = self
            .map_view
            .layered
            .map
            .nav
            .drawn
            .clone()
            .unwrap_or_else(|| self.map_view.layered.map.nav.camera.view());

        (view.view_proj * view.enu_matrix(glam::DVec3::new(lon, lat, altitude)))
            .to_cols_array()
            .map(|v| v as f32)
            .to_vec()
    }

    /// An effect over the frame (`isard_graphic_engine::renderer::effects`): WGSL defining `fn effect(p: vec2<f32>, uv: vec2<f32>) ->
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
        let made = self.map_view.renderer.get_mut().make_effect(&self.wgpu, id, wgsl);
        let compiled = Rc::new(Cell::new(false));
        let (done, redraw) = (compiled.clone(), self.map_view.redraw.clone());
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
        self.map_view.renderer.get_mut().forget_effect(id);
        self.effects_compiled.retain(|(of, _)| *of != id);
    }

    /// Removes a layer and frees its GPU objects (as it drops)
    #[wasm_bindgen(js_name = removeLayer)]
    pub fn remove_layer(&mut self, id: u32) {
        self.map_view.layered.model_files.cancel(id);
        self.model_sources.retain(|(layer, _)| *layer != id);
        self.map_view.layered.map.layers.remove(id);
        self.feature_styles.retain(|&(layer, _), _| layer != id);
    }

    /// Shows a layer or hides it (`Layers::set_visible`): hidden, it is not drawn, not picked, asks for no new tile, and
    /// keeps what it holds
    #[wasm_bindgen(js_name = setLayerVisible)]
    pub fn set_layer_visible(&mut self, id: u32, visible: bool) {
        if self.map_view.layered.map.layers.set_visible(id, visible) {
            (self.map_view.redraw)();
        }
    }

    /// Shows or hides a layer with the group it is made by (`VectorTiles.setVisible`), its own visibility kept: drawn
    /// when both show it
    #[wasm_bindgen(js_name = setLayerGroupVisible)]
    pub fn set_layer_group_visible(&mut self, id: u32, visible: bool) {
        if self.map_view.layered.map.layers.set_group_visible(id, visible) {
            (self.map_view.redraw)();
        }
    }

    /// Puts the layers in the order of `ids` (bottom first): the order the page keeps across its engines
    /// (`MapModel`, the map module's); the layers not in it go on top
    #[wasm_bindgen(js_name = setLayerOrder)]
    pub fn set_layer_order(&mut self, ids: &[u32]) {
        self.map_view.layered.map.layers.reorder(ids);
    }
}

/// The web adapter's export: the layers' failures told to the page
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// `listener` is told what a layer could not load: its id (0: the relief), the failure, the URL as the page gave it;
    /// an outage of a layer's server once. The engine is busy meanwhile: the listener must not call it
    #[wasm_bindgen(js_name = setFailureListener)]
    pub fn set_failure_listener(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "(layer: number, message: string, url: string) => void")]
        listener: js_sys::Function,
    ) {
        self.map_view.failures.listen(Rc::new(move |failure| {
            // It only queues the event (`GeoMap.listenToFailures`): nothing of the page's code throws here
            let _ = listener.call3(
                &JsValue::NULL,
                &failure.layer.into(),
                &failure.message.into(),
                &failure.url.into(),
            );
        }));
    }
}

impl Engine {
    /// Adds a layer under a new id, returned, under the layers kept on top (`Rank::KeptOnTop`)
    pub(crate) fn add_layer(&mut self, layer: Box<dyn Layer>) -> u32 {
        self.map_view.layered.map.layers.add(layer)
    }

    /// The layer of this id if it is a `T`
    pub(crate) fn layer<T: 'static>(&self, id: u32) -> Option<&T> {
        self.map_view.layered.map.layers.layer_of(id)
    }

    /// The layer of this id if it is a `T`
    pub(crate) fn layer_mut<T: 'static>(&mut self, id: u32) -> Option<&mut T> {
        self.map_view.layered.map.layers.layer_of_mut(id)
    }
}

/// Reads a layer's style as the engine's call named `setter` does and changes nothing: asked while the GPU is lost, when
/// no engine is there to refuse it
///
/// # Errors
///
/// What `setter` refuses
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(js_name = checkLayerStyle)]
pub fn check_layer_style(setter: &str, style: &JsValue) -> Result<(), crate::host::Error> {
    use isard_layers::{city::tiles3d, fields, lidar, networks};

    let json = crate::js::json_of(style);

    match setter {
        "setTiles3dStyle" => drop(tiles3d::style::Tiles3dStyle::from_json(&json)?.drawn()?),
        "setPointCloudStyle" => drop(lidar::style::PointCloudStyle::from_json(&json)?),
        "setNetworkStyle" => drop(networks::style::NetworkStyle::from_json(&json)?),
        "setFlowStyle" => drop(fields::layer::FlowStyle::from_json(&json)?.speeds_and_colors()?),
        _ => return Err(format!("{setter}: no style to read").into()),
    }

    Ok(())
}
