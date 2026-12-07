//! The model layer on wgpu: its page API and its loading. The layer itself is the engine's
//! (`isard_engine::models`: the domain's instances beside the model on the GPU), drawn from its list by `render::draw`
//! through the renderer's `encode`. The file is fetched and decoded like a 3D Tiles tile: in a browser in the decoding
//! workers' 3D Tiles module (meshopt, quantization, Draco and KTX2) when there is a pool, else here, its images decoded
//! by the browser; natively here, through the application's network and image decoder (`host::native`, Draco and KTX2
//! included). Its images are made textures of the GPU's memory, mipmapped. The page's bytes of a model are read
//! through a `blob:` URL the layer lets go with it, until models load through `isard-system`'s ports.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use isard_engine::layer::SceneLayer;
pub use isard_engine::models::ModelLayer as SceneModels;
use isard_engine::models::Models;
use isard_graphic_engine::renderer::draw::DrawList;
use isard_graphic_engine::renderer::meshes::UploadedMesh;
use isard_layers::city::models::paths::Path;
use isard_layers::city::models::{Animation, Glow, Highlight, Instance, reach};
use std::cell::RefCell;
use std::rc::Rc;
#[cfg(not(target_arch = "wasm32"))]
use tiles3d::decode;
use tiles3d::decode::Mesh;
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
use web::textures;

/// What arrives once the file is loaded
enum Arrival {
    /// Decoded on this thread, its images still to make (natively: decoded by the application; in a browser: bitmaps)
    Decoded(Box<Mesh>, Images),
    /// Decoded by a worker: `{ anchor, primitives }`
    #[cfg(target_arch = "wasm32")]
    Worker(wasm_bindgen::JsValue),
    Failed(String),
}

/// A decoded mesh's images (one per `Mesh::images`), none where they could not be read
#[cfg(not(target_arch = "wasm32"))]
type Images = Vec<Option<crate::render::layers::tiles3d::gpu::TileImage>>;
#[cfg(target_arch = "wasm32")]
type Images = Vec<Option<web_sys::ImageBitmap>>;

/// The scene's model layer (which it derefs to), its file loading
pub struct ModelLayer {
    scene: SceneModels,
    /// Its file's URL: the page's, resolved against the page, or a `blob:` one for its bytes (`blob`)
    url: String,
    #[cfg(target_arch = "wasm32")]
    blob: bool,
    loading: Loading,
    inbox: Rc<RefCell<Option<Arrival>>>,
}

/// Where the file stands
enum Loading {
    /// Under way: in a browser, the request's number and the controller of a download on this thread
    #[cfg(target_arch = "wasm32")]
    Fetching(u32, Option<web_sys::AbortController>, Option<wasm_bindgen::JsValue>),
    #[cfg(not(target_arch = "wasm32"))]
    Fetching,
    Done,
}

impl std::ops::Deref for ModelLayer {
    type Target = SceneModels;

    fn deref(&self) -> &SceneModels {
        &self.scene
    }
}

impl std::ops::DerefMut for ModelLayer {
    fn deref_mut(&mut self) -> &mut SceneModels {
        &mut self.scene
    }
}

impl ModelLayer {
    /// Starts loading `url`, its instances to come; `redraw` is called when the model arrives
    fn new(engine: &Engine, (url, blob): (String, bool), ground: bool) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let _ = blob;
        let mut layer = Self {
            scene: SceneModels::new(&engine.shared.memory, Models::new(Vec::new(), ground)),
            url,
            #[cfg(target_arch = "wasm32")]
            blob,
            loading: Loading::Done,
            inbox: Rc::default(),
        };

        layer.loading = layer.load(engine);

        layer
    }

    /// Starts loading the file natively: fetched through the application's network, decoded here, its images by the
    /// application's decoder
    #[cfg(not(target_arch = "wasm32"))]
    fn load(&self, engine: &Engine) -> Loading {
        let (inbox, redraw, url) = (self.inbox.clone(), engine.redraw.clone(), self.url.clone());

        crate::host::spawn(async move {
            let arrival = match crate::host::native::fetch_file(&url).await {
                Ok(bytes) => match decode::decode_here(&bytes, &glam::DMat4::IDENTITY, true) {
                    Ok(mesh) => {
                        let mut images = Vec::with_capacity(mesh.images.len());

                        for (bytes, mime) in &mesh.images {
                            images.push(crate::render::layers::tiles3d::gpu::TileImage::of(bytes, mime).await);
                        }

                        Arrival::Decoded(Box::new(mesh), images)
                    }
                    Err(e) => Arrival::Failed(e),
                },
                Err(e) => Arrival::Failed(e),
            };

            *inbox.borrow_mut() = Some(arrival);
            redraw();
        });

        Loading::Fetching
    }

    /// Takes in the file once it has arrived: its images made textures, its mesh put in the GPU's memory
    fn receive(&mut self, frame: &Frame) {
        let Some(arrival) = self.inbox.borrow_mut().take() else {
            return;
        };
        let memory = &frame.shared.memory;
        let ready = match arrival {
            Arrival::Decoded(mut mesh, images) => {
                let images = textures(&self.url, frame, images);
                let reach = reach(
                    mesh.anchor,
                    mesh.primitives
                        .iter()
                        .flat_map(|p| p.positions.as_chunks::<3>().0.iter().copied()),
                );
                let rig = mesh.rig.take();

                let features = mesh.properties.as_ref().map_or(0, |p| p.features.len());

                Ok((
                    UploadedMesh::of_primitives(memory, (mesh.anchor, &mesh.primitives), images, features),
                    rig,
                    reach,
                ))
            }
            #[cfg(target_arch = "wasm32")]
            Arrival::Worker(tile) => self.decoded(frame, &tile),
            Arrival::Failed(e) => Err(e),
        };

        self.loading = Loading::Done;
        match ready {
            Ok((mesh, rig, reach)) => self.scene.set_mesh(&frame.shared.memory, mesh, rig, reach),
            Err(e) => crate::host::error(&format!("Model {}: {e}", self.url)),
        }
    }
}
/// A mesh's images made textures of the GPU's memory as the 3D Tiles' natively (a KTX2 image transcoded, the others
/// mipmapped; none compressed, as the browser's models), and their bytes there
#[cfg(not(target_arch = "wasm32"))]
fn textures(_url: &str, frame: &Frame, images: Images) -> Vec<Option<(isard_rhi::memory::Image, usize)>> {
    images
        .into_iter()
        .map(|image| crate::render::layers::tiles3d::gpu::tile_image(&frame.shared.memory, &image?, false))
        .collect()
}

isard_engine::delegate_state!(ModelLayer, scene);

impl Layer for ModelLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.receive(frame);
        if !matches!(self.loading, Loading::Done) {
            return true;
        }
        SceneLayer::prepare(&mut self.scene, &frame.scene())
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
    /// A layer of a glTF binary model (`.glb`), at its `url` (against the page) or of the page's bytes `data` (an
    /// `ArrayBuffer` or a view of one), its instances to come (`setModelInstances`); `altitude_reference` `"sea"`: their
    /// altitudes above the ellipsoid, else above the relief. A model that fails to load or decode leaves the layer
    /// empty
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) without a URL nor bytes
    #[wasm_bindgen(js_name = addModels)]
    pub fn add_models(
        &mut self,
        url: Option<String>,
        #[wasm_bindgen(unchecked_param_type = "ArrayBuffer | ArrayBufferView | undefined")] data: &JsValue,
        altitude_reference: Option<String>,
    ) -> Result<u32, JsError> {
        let source = model_source(url, data).ok_or_else(|| JsError::new("isard: a model needs a url or data"))?;
        let layer = ModelLayer::new(self, source, altitude_reference.is_none_or(|r| r != "sea"));

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Lights at night the part of a model layer's model from `from` metres up (a street lamp's head) in `r, g, b`;
    /// `from` not a number: none
    #[wasm_bindgen(js_name = setModelGlow)]
    pub fn set_model_glow(&mut self, id: u32, from: f32, r: f32, g: f32, b: f32) {
        if let Some(layer) = self.layer_mut::<ModelLayer>(id) {
            layer.models.glow = (!from.is_nan()).then_some(Glow { from, color: [r, g, b] });
            (self.redraw)();
        }
    }

    /// Highlights the feature `feature` of a model layer's model (an IFC model's element) in `r, g, b`; `feature` not a
    /// number: none
    #[wasm_bindgen(js_name = setModelHighlight)]
    pub fn set_model_highlight(&mut self, id: u32, feature: f32, r: f32, g: f32, b: f32) {
        if let Some(layer) = self.layer_mut::<ModelLayer>(id) {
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
        if let Some(layer) = self.layer_mut::<ModelLayer>(id) {
            layer.models.set_instances(Instance::parse(instances));
            (self.redraw)();
        }
    }

    /// Instances of a model layer moving along paths: `indices` the instance of each path, `times` (ms) and `points`
    /// (longitude, latitude, altitude) of every path in turn, `lengths` the points of each; placed at the map's time
    /// last given (`setModelTime`)
    #[wasm_bindgen(js_name = setModelPaths)]
    pub fn set_model_paths(&mut self, id: u32, indices: &[u32], times: &[f64], points: &[f64], lengths: &[u32]) {
        if let Some(layer) = self.layer_mut::<ModelLayer>(id) {
            layer.models.set_paths(indices, Path::parse(times, points, lengths));
            (self.redraw)();
        }
    }

    /// Where an instance of a model layer stands: longitude, latitude, altitude, heading (none for another)
    #[wasm_bindgen(js_name = modelInstance)]
    pub fn model_instance(&self, id: u32, index: usize) -> Option<Vec<f64>> {
        let instance = self.layer::<ModelLayer>(id)?.models.instances().get(index)?;

        Some(vec![instance.lon, instance.lat, instance.altitude, instance.heading])
    }

    /// Plays clip `clip` of a model layer's model (by its name, else its first) from its start, `speed` seconds of it a
    /// second, looping over its length: on the frames' time, or at the map's time (`setModelTime`) if `clock`; none:
    /// the model at rest
    #[wasm_bindgen(js_name = setModelAnimation)]
    pub fn set_model_animation(&mut self, id: u32, clip: Option<String>, speed: f64, clock: bool) {
        if let Some(layer) = self.layer_mut::<ModelLayer>(id) {
            layer
                .models
                .set_animation(clip.map(|clip| Animation { clip, speed, clock }));
            (self.redraw)();
        }
    }

    /// The map's time (ms): where the instances of a model layer stand along their paths, where a clip following the
    /// clock is
    #[wasm_bindgen(js_name = setModelTime)]
    pub fn set_model_time(&mut self, id: u32, time: f64) {
        if let Some(layer) = self.layer_mut::<ModelLayer>(id)
            && layer.models.place_at(time)
        {
            (self.redraw)();
        }
    }
}

/// A model's file: its URL resolved against the page (the decoding workers fetch it, and a relative URL would be
/// theirs), or a `blob:` URL of the page's bytes; whether it is one. None without either
#[cfg(target_arch = "wasm32")]
fn model_source(url: Option<String>, data: &JsValue) -> Option<(String, bool)> {
    if !data.is_undefined() {
        let options = web_sys::BlobPropertyBag::new();

        options.set_type("model/gltf-binary");

        let blob =
            web_sys::Blob::new_with_buffer_source_sequence_and_options(&js_sys::Array::of1(data), &options).ok()?;

        return web_sys::Url::create_object_url_with_blob(&blob)
            .ok()
            .map(|url| (url, true));
    }

    let url = url?;
    let base = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.base_uri().ok().flatten());
    let resolved = base.and_then(|base| web_sys::Url::new_with_base(&url, &base).ok().map(|u| u.href()));

    Some((resolved.unwrap_or(url), false))
}

/// A model's file natively: its URL or path (the page's bytes are the browser's only)
#[cfg(not(target_arch = "wasm32"))]
fn model_source(url: Option<String>, _data: &JsValue) -> Option<(String, bool)> {
    url.map(|url| (url, false))
}
