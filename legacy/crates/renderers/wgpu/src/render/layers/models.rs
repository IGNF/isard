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
use isard_layers::city::placed::models::{BuiltInModel, TreeColors};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
mod web;

/// What arrives once the file is loaded
enum Arrival {
    /// Decoded into a mesh, by a thread natively, by a worker in a browser (its words read back, `Mesh::from_words`),
    /// with its images (one per `Mesh::images`, none where they could not be read): decoded by the application's
    /// decoder natively; in a page prepared by the worker (a glTF binary's) or decoded by the browser (a COLLADA
    /// document's)
    Decoded(
        Box<isard_graphic_engine::formats::gltf::Mesh>,
        Vec<Option<DecodedImage>>,
    ),
}

/// What arrives, and how it joins what arrived before
struct Arriving {
    arrival: Arrival,
    /// The storey these primitives are of: an IFC model arrives storey by storey, each one's primitives added to those
    /// before it; none: the whole model
    storey: Option<u32>,
    /// The file's last part: the layer no longer loading once it is in
    last: bool,
}

/// An image of a model decoded natively by the application's decoder
#[cfg(not(target_arch = "wasm32"))]
type DecodedImage = crate::render::layers::tiles3d::gpu::TileImage;

/// An image of a model in a page: an `ImageBitmap`, or a texture a worker compressed or transcoded
#[cfg(target_arch = "wasm32")]
type DecodedImage = JsValue;

/// The scene's model layer (which it derefs to), its file once arrived
pub struct ModelFileLayer {
    scene: HeldModels,
    /// Its file's URL (a `blob:` one for the page's bytes, which the page lets go), which its errors name
    url: String,
    /// Its file once arrived (an IFC file's storeys as each arrives), put in the GPU's memory by the next frame
    inbox: Rc<RefCell<Vec<Arriving>>>,
    /// Its file not yet arrived nor failed: the map still loading
    loading: bool,
    /// The instances the page gave; none: the model where its file places it (an IFC model's `place`)
    instances_given: bool,
    /// Where its file places the model, once arrived (an IFC file that says): its one instance when the page gives
    /// none
    file_place: Option<Instance>,
    /// An IFC model's summary as the worker read it (`IfcFile.summary`): its place, its storeys, its elements;
    /// undefined for another model
    #[cfg(target_arch = "wasm32")]
    ifc: JsValue,
}

impl ModelFileLayer {
    /// The instances the page gives; none: the model where its file places it, once arrived (nowhere if it does not
    /// say)
    fn set_instances(&mut self, instances: Option<&[f64]>) {
        self.instances_given = instances.is_some();
        self.scene.models.set_instances(match instances {
            Some(numbers) => Instance::parse(numbers),
            None => self.file_place.into_iter().collect(),
        });
    }
}

impl ModelFileLayer {
    /// The instances a layer of placed things chose (`render::layers::placed`)
    pub(crate) fn set_placed_instances(&mut self, instances: Vec<Instance>) {
        self.instances_given = true;
        self.scene.models.set_instances(instances);
    }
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
    /// Takes in what arrived of the file: its images made textures, its mesh put in the GPU's memory (an IFC storey's
    /// primitives added to those before it)
    fn receive(&mut self, frame: &Frame) {
        let arrived = std::mem::take(&mut *self.inbox.borrow_mut());

        for Arriving { arrival, storey, last } in arrived {
            if last {
                self.loading = false;
            }
            self.take(frame, arrival, storey);
        }
    }

    /// One arrival put in the GPU's memory: the model, or one storey of an IFC model added to those before it
    fn take(&mut self, frame: &Frame, arrival: Arrival, storey: Option<u32>) {
        let memory = &frame.shared.memory;
        let ready: Result<_, String> = match arrival {
            #[cfg(not(target_arch = "wasm32"))]
            Arrival::Decoded(mesh, images) => {
                let images = images
                    .into_iter()
                    .map(|image| crate::render::layers::tiles3d::gpu::tile_image(memory, &image?, false))
                    .collect();

                Ok(uploaded(memory, *mesh, images))
            }
            #[cfg(target_arch = "wasm32")]
            Arrival::Decoded(mesh, images) => Ok(web::upload_mesh(frame, *mesh, images)),
        };

        match (ready, storey) {
            (Ok((mesh, _, reach)), Some(storey)) => {
                self.scene.models.add_primitive_storeys(storey, mesh.primitives.len());
                self.scene.add_mesh(memory, mesh, reach);
            }
            (Ok((mesh, rig, reach)), None) => self.scene.set_mesh(memory, mesh, rig, reach),
            (Err(e), _) => crate::host::error(&format!("Model {}: {e}", self.url)),
        }
    }
}

/// A decoded model put in the GPU's memory with its images (one per `Mesh::images`, none where they could not be
/// read): its mesh, its rig, how far it reaches from its foot. Natively and for a COLLADA document a worker decoded
/// (`Mesh::from_words`)
fn uploaded(
    memory: &isard_rhi::wgpu::memory::Memory,
    mut mesh: isard_graphic_engine::formats::gltf::Mesh,
    images: Vec<Option<(isard_rhi::memory::Image, usize)>>,
) -> (
    isard_graphic_engine::renderer::meshes::UploadedMesh,
    Option<isard_graphic_engine::formats::gltf::animation::Rig>,
    f64,
) {
    let reach = isard_layers::city::models::reach(
        mesh.anchor,
        mesh.primitives
            .iter()
            .flat_map(|p| p.positions.as_chunks::<3>().0.iter().copied()),
    );
    let uploaded = isard_graphic_engine::renderer::meshes::UploadedMesh::of_primitives(
        memory,
        (mesh.anchor, &mesh.primitives),
        images,
        mesh.listed_features,
    );

    (uploaded, mesh.rig.take(), reach)
}

#[cfg(target_arch = "wasm32")]
impl Drop for ModelFileLayer {
    /// Frees the decoded images still waiting
    fn drop(&mut self) {
        for Arriving { arrival, .. } in self.inbox.borrow_mut().drain(..) {
            let Arrival::Decoded(_, images) = arrival;

            isard_engine::tiles3d::close(&images.into_iter().flatten().collect());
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
    /// `altitude_reference` `"sea"`: their altitudes above the ellipsoid, else above the relief. `built_in`: a model
    /// isard makes in place of a file (`placed::models::BuiltInModel::of`: a tree, a street lamp, street furniture), a
    /// tree's `colors` its trunk's then its crown's (linear RGBA; not numbers: its own). A model that fails to load or decode, or a format or
    /// a built-in model not known, leaves the layer empty. This export and `ModelTaskHost.start`, with their
    /// `format` as a string, leave the legacy engine with slice 8 (the engine and the map, `docs/contribute/target.md`)
    #[wasm_bindgen(js_name = addModels)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: its optional format is handed over as a string"
    )]
    pub fn add_models(
        &mut self,
        url: String,
        altitude_reference: Option<String>,
        format: Option<String>,
        built_in: Option<String>,
        colors: Option<Vec<f32>>,
    ) -> u32 {
        let ground = altitude_reference.is_none_or(|r| r != "sea");
        let mut layer = ModelFileLayer {
            scene: HeldModels::new(&self.shared.memory, ModelLayer::new(Vec::new(), ground)),
            url,
            inbox: Rc::default(),
            loading: true,
            instances_given: false,
            file_place: None,
            #[cfg(target_arch = "wasm32")]
            ifc: JsValue::UNDEFINED,
        };

        layer.models.place_at(self.map.time);

        if let Some(name) = built_in {
            return self.add_built_in_models(layer, &name, colors.as_deref());
        }

        let url = layer.url.clone();
        let id = self.add_layer(Box::new(layer));

        let loading = isard_layers::city::models::file::ModelFormat::of(format.as_deref())
            .and_then(|format| self.map.model_files.load(id, &url, format));

        if let Err(e) = loading {
            self.model_failed(id, &e);
        }

        id
    }

    /// The layer of a model isard makes (`BuiltInModel`), its mesh made here and put in the GPU's memory by the next
    /// frame, as a decoded file's
    fn add_built_in_models(&mut self, layer: ModelFileLayer, name: &str, colors: Option<&[f32]>) -> u32 {
        let inbox = layer.inbox.clone();
        let id = self.add_layer(Box::new(layer));
        let Some(model) = BuiltInModel::of(name) else {
            self.model_failed(id, &format!("no built-in model {name}"));

            return id;
        };
        // A color whose first number is not one: the model's own
        let color = |at: usize| {
            let color: [f32; 4] = colors?.get(at..at + 4)?.try_into().ok()?;

            color[0].is_finite().then_some(color)
        };
        let colors = TreeColors {
            trunk: color(0),
            crown: color(4),
        };

        inbox.borrow_mut().push(Arriving {
            arrival: Arrival::Decoded(Box::new(model.mesh(colors)), Vec::new()),
            storey: None,
            last: true,
        });
        (self.redraw)();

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
    /// (longitude, latitude, altitude, heading, pitch, roll in degrees, scale), none on a path (`setModelPaths`);
    /// undefined: the model where its file places it (an IFC file's place), once arrived
    #[wasm_bindgen(js_name = setModelInstances)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: its optional numbers are handed over as a vector"
    )]
    pub fn set_model_instances(&mut self, id: u32, instances: Option<Vec<f64>>) {
        if let Some(layer) = self.layer_mut::<ModelFileLayer>(id) {
            layer.set_instances(instances.as_deref());
            (self.redraw)();
        }
    }

    /// Shows an IFC model layer's storeys from the lowest up to `up_to` (an index of its summary's `storeys`), the
    /// primitives of those above not drawn; undefined: all
    #[wasm_bindgen(js_name = setModelStoreys)]
    pub fn set_model_storeys(&mut self, id: u32, up_to: Option<u32>) {
        if let Some(layer) = self.layer_mut::<ModelFileLayer>(id) {
            layer.models.set_storeys_up_to(up_to);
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
        self.flows_at_map_time(time);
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

    /// Loads the model file at `url`, in `format` (`"glb"`, `"collada"`, `"ifc"`), for layer `layer` as the worker pool's
    /// request `request`
    #[wasm_bindgen(method)]
    fn start(this: &ModelTaskHost, layer: u32, request: u32, url: &str, format: &str);

    /// The worker pool's request `request` is no longer wanted: aborted
    #[wasm_bindgen(method)]
    fn cancel(this: &ModelTaskHost, request: u32);

    /// The model of the worker pool's request `request` is let go (its layer removed, or the engine freed): what the
    /// worker keeps for it goes too (an IFC file kept open for its elements' properties)
    #[wasm_bindgen(method)]
    fn forget(this: &ModelTaskHost, request: u32);
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(typescript_custom_section)]
const MODEL_TASK_HOST: &str = r#"
/** The page's side of the model tasks (`setModelTasks`): its decoding workers */
export interface ModelTaskHost {
  /** Loads the model file at `url`, in `format`, for layer `layer` as the worker pool's request `request`; the model
   * given back by `modelArrived` (an IFC file's storey by storey by `ifcStoreyArrived`), or `modelFailed` */
  start(layer: number, request: number, url: string, format: 'glb' | 'collada' | 'ifc'): void;
  /** The worker pool's request `request` is no longer wanted: aborted */
  cancel(request: number): void;
  /** The model of the worker pool's request `request` is let go (its layer removed, or the engine freed): what the
   * worker keeps for it goes too (an IFC file kept open for its elements' properties) */
  forget(request: number): void;
}
"#;

/// `Tasks` on the page's decoding workers: each model comes back through the page's own call (`modelArrived`); a
/// layer's task numbered as one request of the worker pool, which the 3D Tiles share
#[cfg(target_arch = "wasm32")]
struct PageModelTasks {
    host: ModelTaskHost,
    /// The pool's request of each layer's task, until its layer goes (what the worker keeps for it let go then)
    requests: std::collections::HashMap<u32, u32>,
}

#[cfg(target_arch = "wasm32")]
impl isard_system::Tasks for PageModelTasks {
    fn broadcast(&mut self, _version: u32, _state: &[u8]) {}

    fn start(&mut self, task: isard_system::Task) {
        // Written by `ModelFiles::load`: one not read back is a fault of the engine's, said, its layer never arriving
        let (format, url) = match isard_layers::city::models::file::ModelFormat::read_task_input(&task.input) {
            Ok(read) => read,
            Err(e) => return crate::host::error(&e),
        };
        let request = isard_system::next_task_id();

        self.requests.insert(task.id, request);
        self.host.start(task.id, request, url, format.name());
    }

    fn cancel(&mut self, id: u32) {
        if let Some(request) = self.requests.remove(&id) {
            self.host.cancel(request);
        }
    }

    fn forget(&mut self, id: u32) {
        if let Some(request) = self.requests.remove(&id) {
            self.host.forget(request);
        }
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

    /// The model of layer `id` a worker decoded (`ModelTaskHost::start`), as the threads hand a model over natively:
    /// its mesh in words (`Mesh::to_words`), put in the GPU's memory by the next frame. `images`: those of a glTF
    /// binary, prepared by the worker (one per index of the mesh's images: an `ImageBitmap`, a `CompressedTexture`,
    /// or null), closed if the layer is gone; none for a COLLADA document, whose images the browser then decodes
    #[wasm_bindgen(js_name = modelArrived)]
    pub fn model_arrived(
        &mut self,
        id: u32,
        words: &[u64],
        #[wasm_bindgen(
            unchecked_param_type = "(ImageBitmap | import('./isard_ktx2.js').CompressedTexture | null)[] | undefined"
        )]
        images: Option<js_sys::Array>,
    ) {
        self.map.model_files.arrived(id);
        let Some(images) = images else {
            return self.words_arrived(id, words, None, true);
        };
        let mesh = isard_graphic_engine::formats::gltf::Mesh::from_words(words);
        let (Some(layer), Ok(mesh)) = (self.layer_mut::<ModelFileLayer>(id), mesh) else {
            isard_engine::tiles3d::close(&images);
            if let Err(e) = isard_graphic_engine::formats::gltf::Mesh::from_words(words) {
                self.model_failed(id, &e);
            }
            return;
        };

        layer.inbox.borrow_mut().push(Arriving {
            arrival: Arrival::Decoded(
                Box::new(mesh),
                images.iter().map(|image| image.is_object().then_some(image)).collect(),
            ),
            storey: None,
            last: true,
        });
        (self.redraw)();
    }

    /// One storey of the IFC model of layer `id` the worker meshed (`ModelTaskHost::start`), its primitives in words
    /// (`Mesh::to_words`, about the first storey's anchor), added by the next frame to the storeys before it; `storey`
    /// its index in the summary's storeys; `ifc` the summary (`IfcFile.summary`, parsed), with the first storey only:
    /// its place the model's instance when the page gives none, the rest given back by `modelIfc` and `modelFeature`;
    /// `last`: the file's last storey, the layer no longer loading
    #[wasm_bindgen(js_name = ifcStoreyArrived)]
    pub fn ifc_storey_arrived(
        &mut self,
        id: u32,
        words: &[u64],
        storey: u32,
        #[wasm_bindgen(unchecked_param_type = "IfcSummary | undefined")] ifc: JsValue,
        last: bool,
    ) {
        if last {
            self.map.model_files.arrived(id);
        }
        let Some(layer) = self.layer_mut::<ModelFileLayer>(id) else {
            return;
        };
        if !ifc.is_undefined() {
            web::take_ifc(layer, ifc);
        }
        self.words_arrived(id, words, Some(storey), last);
    }

    /// A model of layer `id` in words (`Mesh::to_words`), or one storey of it: its images decoded by the browser, then
    /// put in the layer's inbox for the next frame
    fn words_arrived(&mut self, id: u32, words: &[u64], storey: Option<u32>, last: bool) {
        let mesh = match isard_graphic_engine::formats::gltf::Mesh::from_words(words) {
            Ok(mesh) => mesh,
            Err(e) => return self.model_failed(id, &e),
        };
        let Some(layer) = self.layer::<ModelFileLayer>(id) else {
            return;
        };
        let (inbox, redraw) = (layer.inbox.clone(), self.redraw.clone());

        crate::host::spawn(async move {
            let mut images = Vec::with_capacity(mesh.images.len());

            for (bytes, mime) in &mesh.images {
                images.push(web::decode_image(bytes, mime).await);
            }
            inbox.borrow_mut().push(Arriving {
                arrival: Arrival::Decoded(Box::new(mesh), images),
                storey,
                last,
            });
            redraw();
        });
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
                inbox.borrow_mut().push(Arriving {
                    arrival: Arrival::Decoded(Box::new(mesh), images),
                    storey: None,
                    last: true,
                });
                redraw();
            });
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// An IFC model layer's summary (`IfcSummary`: where its file places it, its storeys from the lowest up, its
    /// elements); undefined for another model or before its first storey arrived
    #[wasm_bindgen(js_name = modelIfc, unchecked_return_type = "IfcSummary | undefined")]
    #[must_use]
    pub fn model_ifc(&self, id: u32) -> JsValue {
        self.layer::<ModelFileLayer>(id)
            .map_or(JsValue::UNDEFINED, |layer| layer.ifc.clone())
    }

    /// The element `index` of an IFC model layer (`hit.index` of a pick): its IFC class, name and storey
    /// (`IfcElement`, its properties read by the worker keeping its file); undefined for another model or index
    #[wasm_bindgen(js_name = modelFeature, unchecked_return_type = "IfcElement | undefined")]
    #[must_use]
    pub fn model_feature(&self, id: u32, index: u32) -> JsValue {
        self.layer::<ModelFileLayer>(id)
            .and_then(|layer| js_sys::Reflect::get(&layer.ifc, &"elements".into()).ok())
            .filter(js_sys::Array::is_array)
            .map_or(JsValue::UNDEFINED, |elements| js_sys::Array::from(&elements).get(index))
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
