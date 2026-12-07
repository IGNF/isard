//! The model layer on wgpu: its page API and the arrival of its file. The layer itself is the engine's
//! (`isard_engine::models`: the domain's instances beside the model on the GPU), drawn from its list by `render::draw`
//! through the renderer's `encode`. Its file is loaded by the map's model tasks (`isard_layers::city::models::file`,
//! the `Tasks` port): natively by the application's threads, which download and decode it, its images then decoded by
//! the application's decoder; in a browser by the page's decoding workers (Draco and KTX2 decoded there, its images by
//! the browser), which hand it back through `modelArrived`. Its images are made textures of the GPU's memory, mipmapped.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use isard_engine::layer::SceneLayer;
use isard_engine::map::Slot;
use isard_engine::models::HeldModels;
use isard_graphic_engine::renderer::draw::DrawList;
use isard_layers::city::models::paths::Path;
use isard_layers::city::models::{Animation, Glow, Highlight, Instance, ModelLayer};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
mod web;

/// What arrives once the file is loaded
enum Arrival {
    /// Decoded by a thread, its images by the application's decoder (one per `Mesh::images`, none where they could not
    /// be read)
    #[cfg(not(target_arch = "wasm32"))]
    Decoded(
        Box<isard_graphic_engine::formats::gltf::Mesh>,
        Vec<Option<crate::render::layers::tiles3d::gpu::TileImage>>,
    ),
    /// Decoded by a worker: `{ anchor, primitives, rig }`
    #[cfg(target_arch = "wasm32")]
    Worker(JsValue),
}

/// The scene's model layer (which it derefs to), its file once arrived
pub struct ModelFileLayer {
    scene: HeldModels,
    /// Its file's URL (a `blob:` one for the page's bytes, which the page lets go), which its errors name
    url: String,
    /// Its file once arrived, put in the GPU's memory by the next frame
    inbox: Rc<RefCell<Option<Arrival>>>,
    /// Its file not yet arrived nor failed: the map still loading
    loading: bool,
}

impl std::ops::Deref for ModelFileLayer {
    type Target = HeldModels;

    fn deref(&self) -> &HeldModels {
        &self.scene
    }
}

impl std::ops::DerefMut for ModelFileLayer {
    fn deref_mut(&mut self) -> &mut HeldModels {
        &mut self.scene
    }
}

impl ModelFileLayer {
    /// Takes in the file once it has arrived: its images made textures, its mesh put in the GPU's memory
    fn receive(&mut self, frame: &Frame) {
        let Some(arrival) = self.inbox.borrow_mut().take() else {
            return;
        };
        self.loading = false;
        let memory = &frame.shared.memory;
        let ready: Result<_, String> = match arrival {
            #[cfg(not(target_arch = "wasm32"))]
            Arrival::Decoded(mut mesh, images) => {
                use isard_graphic_engine::renderer::meshes::UploadedMesh;

                let images = images
                    .into_iter()
                    .map(|image| crate::render::layers::tiles3d::gpu::tile_image(memory, &image?, false))
                    .collect();
                let reach = isard_layers::city::models::reach(
                    mesh.anchor,
                    mesh.primitives
                        .iter()
                        .flat_map(|p| p.positions.as_chunks::<3>().0.iter().copied()),
                );

                Ok((
                    UploadedMesh::of_primitives(memory, (mesh.anchor, &mesh.primitives), images, mesh.listed_features),
                    mesh.rig.take(),
                    reach,
                ))
            }
            #[cfg(target_arch = "wasm32")]
            Arrival::Worker(tile) => web::upload_model(frame, &tile),
        };

        match ready {
            Ok((mesh, rig, reach)) => self.scene.set_mesh(memory, mesh, rig, reach),
            Err(e) => crate::host::error(&format!("Model {}: {e}", self.url)),
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for ModelFileLayer {
    /// Frees the decoded images still waiting
    fn drop(&mut self) {
        if let Some(Arrival::Worker(tile)) = self.inbox.borrow_mut().take() {
            crate::render::layers::tiles3d::fetch::close_decoded(&tile);
        }
    }
}

isard_engine::delegate_state!(ModelFileLayer, scene);

impl Layer for ModelFileLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.receive(frame);
        SceneLayer::prepare(&mut self.scene, &frame.scene()) || self.loading
    }

    fn draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some((SceneLayer::list(&self.scene).0, &self.scene))
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some(SceneLayer::list(&self.scene))
    }

    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        SceneLayer::stages(&self.scene)
    }
}

#[wasm_bindgen]
impl Engine {
    /// A layer of a model file at `url` (resolved against the page, or a `blob:` URL of the page's bytes): a glTF
    /// binary, or a COLLADA document (`format` `"collada"`, its textures next to it), loaded by the map's model tasks
    /// (`setModelTasks`), its instances to come (`setModelInstances`), placed at the map's time (`setMapTime`);
    /// `altitude_reference` `"sea"`: their altitudes above the ellipsoid, else above the relief. A model that fails to
    /// load or decode, or a format not known, leaves the layer empty
    #[wasm_bindgen(js_name = addModels)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: its optional format is handed over as a string"
    )]
    pub fn add_models(&mut self, url: String, altitude_reference: Option<String>, format: Option<String>) -> u32 {
        let ground = altitude_reference.is_none_or(|r| r != "sea");
        let mut layer = ModelFileLayer {
            scene: HeldModels::new(&self.shared.memory, ModelLayer::new(Vec::new(), ground)),
            url,
            inbox: Rc::default(),
            loading: true,
        };

        layer.models.place_at(self.map.time);

        let url = layer.url.clone();
        let id = self.add_layer(Box::new(layer));

        let loading = isard_layers::city::models::file::ModelFormat::of(format.as_deref())
            .and_then(|format| self.map.model_files.load(id, &url, format));

        if let Err(e) = loading {
            self.model_failed(id, &e);
        }

        id
    }

    /// Lights at night the part of a model layer's model from `from` metres up (a street lamp's head) in `r, g, b`;
    /// `from` not a number: none
    #[wasm_bindgen(js_name = setModelGlow)]
    pub fn set_model_glow(&mut self, id: u32, from: f32, r: f32, g: f32, b: f32) {
        if let Some(layer) = self.layer_mut::<ModelFileLayer>(id) {
            layer.models.glow = (!from.is_nan()).then_some(Glow { from, color: [r, g, b] });
            (self.redraw)();
        }
    }

    /// Highlights the feature `feature` of a model layer's model (an IFC model's element) in `r, g, b`; `feature` not a
    /// number: none
    #[wasm_bindgen(js_name = setModelHighlight)]
    pub fn set_model_highlight(&mut self, id: u32, feature: f32, r: f32, g: f32, b: f32) {
        if let Some(layer) = self.layer_mut::<ModelFileLayer>(id) {
            layer.models.highlight = (!feature.is_nan()).then_some(Highlight {
                feature,
                color: [r, g, b],
            });
            (self.redraw)();
        }
    }

    /// Replaces the instances of a model layer: `isard_layers::city::models::INSTANCE_NUMBERS` numbers each
    /// (longitude, latitude, altitude, heading, pitch, roll in degrees, scale), none on a path (`setModelPaths`)
    #[wasm_bindgen(js_name = setModelInstances)]
    pub fn set_model_instances(&mut self, id: u32, instances: &[f64]) {
        if let Some(layer) = self.layer_mut::<ModelFileLayer>(id) {
            layer.models.set_instances(Instance::parse(instances));
            (self.redraw)();
        }
    }

    /// Instances of a model layer moving along paths: `indices` the instance of each path, `times` (ms) and `points`
    /// (longitude, latitude, altitude) of every path in turn, `lengths` the points of each; placed at the map's time
    /// last given (`setMapTime`)
    #[wasm_bindgen(js_name = setModelPaths)]
    pub fn set_model_paths(&mut self, id: u32, indices: &[u32], times: &[f64], points: &[f64], lengths: &[u32]) {
        if let Some(layer) = self.layer_mut::<ModelFileLayer>(id) {
            layer.models.set_paths(indices, Path::parse(times, points, lengths));
            (self.redraw)();
        }
    }

    /// Where an instance of a model layer stands: longitude, latitude, altitude, heading (none for another)
    #[wasm_bindgen(js_name = modelInstance)]
    pub fn model_instance(&self, id: u32, index: usize) -> Option<Vec<f64>> {
        let instance = self.layer::<ModelFileLayer>(id)?.models.instances().get(index)?;

        Some(vec![instance.lon, instance.lat, instance.altitude, instance.heading])
    }

    /// Plays clip `clip` of a model layer's model (by its name, else its first), `speed` seconds of it a second,
    /// looping over its length: on the frames' time from `since` (ms, `performance.now()`'s clock: the page keeps it
    /// across a new engine), or at the map's time (`setMapTime`) if `clock`; none: the model at rest
    #[wasm_bindgen(js_name = setModelAnimation)]
    pub fn set_model_animation(&mut self, id: u32, clip: Option<String>, speed: f64, clock: bool, since: f64) {
        if let Some(layer) = self.layer_mut::<ModelFileLayer>(id) {
            layer.models.set_animation(clip.map(|clip| Animation {
                clip,
                speed,
                clock,
                since,
            }));
            (self.redraw)();
        }
    }

    /// The map's time (ms since 1970): the instances of every model layer placed where their paths are then, a clip
    /// following the clock moved there; kept for the model layers added after. One call a change of the time for all
    /// of them
    #[wasm_bindgen(js_name = setMapTime)]
    pub fn set_map_time(&mut self, time: f64) {
        let mut moved = false;

        self.map.time = time;
        for (_, slot) in self.map.layers.iter_mut() {
            let Slot::Layer(layer) = slot else { continue };
            let layer: &mut dyn std::any::Any = layer.as_mut();

            if let Some(models) = layer.downcast_mut::<ModelFileLayer>() {
                moved |= models.models.place_at(time);
            }
        }
        if moved {
            (self.redraw)();
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    /// The page's side of the model tasks (`setModelTasks`): its decoding workers
    pub type ModelTaskHost;

    /// Loads the model file at `url`, in `format` (`"glb"`, `"collada"`), for layer `layer` as the worker pool's
    /// request `request`
    #[wasm_bindgen(method)]
    fn start(this: &ModelTaskHost, layer: u32, request: u32, url: &str, format: &str);

    /// The worker pool's request `request` is no longer wanted: aborted
    #[wasm_bindgen(method)]
    fn cancel(this: &ModelTaskHost, request: u32);
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(typescript_custom_section)]
const MODEL_TASK_HOST: &str = r#"
/** The page's side of the model tasks (`setModelTasks`): its decoding workers */
export interface ModelTaskHost {
  /** Loads the model file at `url`, in `format`, for layer `layer` as the worker pool's request `request`; the model
   * given back by `modelArrived`, or `modelFailed` */
  start(layer: number, request: number, url: string, format: 'glb' | 'collada'): void;
  /** The worker pool's request `request` is no longer wanted: aborted */
  cancel(request: number): void;
}
"#;

/// `Tasks` on the page's decoding workers: each model comes back through the page's own call (`modelArrived`); a
/// layer's task numbered as one request of the worker pool, which the 3D Tiles share
#[cfg(target_arch = "wasm32")]
struct PageModelTasks {
    host: ModelTaskHost,
    /// The pool's request of each layer's task
    requests: std::collections::HashMap<u32, u32>,
}

#[cfg(target_arch = "wasm32")]
impl isard_system::Tasks for PageModelTasks {
    fn broadcast(&mut self, _version: u32, _state: &[u8]) {}

    fn start(&mut self, task: isard_system::Task) {
        let request = crate::render::layers::tiles3d::next_request();

        // The task's input: the format's name, a space, the URL (`ModelFormat::task_input`)
        let input = String::from_utf8_lossy(&task.input);
        let (format, url) = input.split_once(' ').unwrap_or(("glb", &input));

        self.requests.insert(task.id, request);
        self.host.start(task.id, request, url, format);
    }

    fn cancel(&mut self, id: u32) {
        if let Some(request) = self.requests.remove(&id) {
            self.host.cancel(request);
        }
    }

    fn forget(&mut self, id: u32) {
        self.requests.remove(&id);
    }

    fn finished(&mut self) -> Vec<(u32, isard_system::Output)> {
        Vec::new()
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Where the model layers' files are loaded: the page's decoding workers, through `host`. Without it a model layer
    /// stays empty
    #[wasm_bindgen(js_name = setModelTasks)]
    pub fn set_model_tasks(&mut self, host: ModelTaskHost) {
        self.map.model_files.set_host(Box::new(PageModelTasks {
            host,
            requests: std::collections::HashMap::new(),
        }));
    }

    /// The model of layer `id` a worker decoded (`ModelTaskHost::start`): `{ anchor, primitives, rig }`, put in the
    /// GPU's memory by the next frame; its bitmaps closed if the layer is gone
    #[wasm_bindgen(js_name = modelArrived)]
    pub fn model_arrived(&mut self, id: u32, decoded: JsValue) {
        self.map.model_files.arrived(id);
        match self.layer_mut::<ModelFileLayer>(id) {
            Some(layer) => {
                *layer.inbox.borrow_mut() = Some(Arrival::Worker(decoded));
                (self.redraw)();
            }
            None => crate::render::layers::tiles3d::fetch::close_decoded(&decoded),
        }
    }
}

/// Natively, the application gives the threads that load the model files (`isard_layers::city::models::file`)
#[cfg(not(target_arch = "wasm32"))]
impl Engine {
    /// Where the model layers' files are loaded from now on: threads running `file::download_and_decode` (the
    /// application's network), whose results each frame takes (`take_model_files`)
    pub fn set_model_tasks(&mut self, host: Box<dyn isard_system::Tasks>) {
        self.map.model_files.set_host(host);
    }

    /// The model files the threads finished, each layer's images then decoded by the application's decoder (as it
    /// answers later) and put in the GPU's memory by the frame after
    pub(crate) fn take_model_files(&mut self) {
        for (id, decoded) in self.map.model_files.finished() {
            let mesh = match decoded {
                Ok(mesh) => mesh,
                Err(e) => {
                    self.model_failed(id, &e);
                    continue;
                }
            };
            let Some(layer) = self.layer::<ModelFileLayer>(id) else {
                continue;
            };
            let (inbox, redraw) = (layer.inbox.clone(), self.redraw.clone());

            crate::host::spawn(async move {
                let mut images = Vec::with_capacity(mesh.images.len());

                for (bytes, mime) in &mesh.images {
                    images.push(crate::render::layers::tiles3d::gpu::TileImage::of(bytes, mime).await);
                }
                *inbox.borrow_mut() = Some(Arrival::Decoded(Box::new(mesh), images));
                redraw();
            });
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// The model of layer `id` could not be loaded or decoded: `message` reported, the layer left empty (nothing said
    /// for a layer removed meanwhile, whose request was aborted)
    #[wasm_bindgen(js_name = modelFailed)]
    pub fn model_failed(&mut self, id: u32, message: &str) {
        self.map.model_files.arrived(id);
        if let Some(layer) = self.layer_mut::<ModelFileLayer>(id) {
            layer.loading = false;
            crate::host::error(&format!("Model {}: {message}", layer.url));
        }
    }
}
