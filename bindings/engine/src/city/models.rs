//! The model layer on wgpu: its page API and the arrival of its file. The layer itself is the engine's
//! (`isard_layers::city::models::layer`: the domain's instances beside the model on the GPU), drawn from its list by the renderer
//! through the renderer's `encode`. Its file is loaded by the map's model tasks (`isard_layers::city::models::file`,
//! the `Tasks` port): natively by the application's threads, which download and decode it, its images then decoded by
//! the application's decoder; in a browser by the page's decoding workers (Draco and KTX2 decoded there, its images by
//! the browser), which hand it back through `taskArrived`. Its images are made textures of the GPU's memory, mipmapped.

use crate::engine::Engine;
#[cfg(target_arch = "wasm32")]
use crate::imagery::prepared_image::prepared_images;
use isard_graphic_engine::formats::gltf::Mesh;
use isard_graphic_engine::renderer::images::{MeshImages, upload_images};
use isard_graphic_engine::renderer::meshes::UploadedMesh;
use isard_layers::city::models::layer::HeldModels;
use isard_layers::city::models::paths::Path;
use isard_layers::city::models::{Animation, Glow, Highlight, Instance, ModelLayer};
use isard_layers::city::placed::models::{BuiltInModel, TreeColors};
use isard_rhi::memory::Gpu;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
mod web;

/// What arrives once the file is loaded, and how it joins what arrived before
struct Arriving {
    /// The mesh a thread natively, a worker in a browser decoded, or made here (a built-in model)
    mesh: Box<Mesh>,
    /// Its images (one per `Mesh::images`, none where they could not be read): decoded by the application's decoder
    /// natively; in a page prepared by the worker (a glTF binary's) or decoded by the browser (a COLLADA document's)
    images: MeshImages,
    /// The storey these primitives are of: an IFC model arrives storey by storey, each one's primitives added to those
    /// before it; none: the whole model
    storey: Option<u32>,
    /// The file's last part: the layer no longer loading once it is in
    last: bool,
}

/// What the engine keeps of a model layer's file beside the layer itself (`HeldModels`, which the map holds): where it
/// comes from, what arrived of it, what it says of the model's place
pub struct ModelSource {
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

impl ModelSource {
    /// The instances the page gives to the layer `held`; none: the model where its file places it, once arrived
    /// (nowhere if it does not say)
    fn set_instances(&mut self, held: &mut HeldModels, instances: Option<&[f64]>) {
        self.instances_given = instances.is_some();
        held.models.set_instances(match instances {
            Some(numbers) => Instance::parse(numbers),
            None => self.file_place.into_iter().collect(),
        });
    }
}

impl ModelSource {
    /// Takes into the layer `held` what arrived of the file: its images made textures, its mesh put in the GPU's
    /// memory (an IFC storey's primitives added to those before it)
    fn receive(&mut self, gpu: &dyn Gpu, held: &mut HeldModels) {
        let arrived = std::mem::take(&mut *self.inbox.borrow_mut());

        for arriving in arrived {
            if arriving.last {
                self.loading = false;
            }
            self.take(gpu, held, arriving);
        }
    }

    /// One arrival put in the GPU's memory: the model, or one storey of an IFC model added to those before it
    fn take(&self, gpu: &dyn Gpu, held: &mut HeldModels, arriving: Arriving) {
        let Arriving {
            mut mesh,
            images,
            storey,
            ..
        } = arriving;
        let images = upload_images(gpu, images, false, |e| {
            isard_system::platform::warn(&format!("Model {}: a texture not read: {e}", self.url));
        });
        let reach = isard_layers::city::models::reach(
            mesh.anchor,
            mesh.primitives
                .iter()
                .flat_map(|p| p.positions.as_chunks::<3>().0.iter().copied()),
        );
        let uploaded = UploadedMesh::of_primitives(gpu, (mesh.anchor, &mesh.primitives), images, mesh.listed_features);

        if let Some(storey) = storey {
            held.models.add_primitive_storeys(storey, uploaded.primitives.len());
            held.add_mesh(gpu, uploaded, reach);
        } else {
            held.set_mesh(gpu, uploaded, mesh.rig.take(), reach);
        }
    }
}

impl Engine {
    /// What the engine keeps of the file of model layer `id`, with the layer
    pub(super) fn model_mut(&mut self, id: u32) -> Option<(&mut ModelSource, &mut HeldModels)> {
        let (_, source) = self.model_sources.iter_mut().find(|(layer, _)| *layer == id)?;

        Some((source, self.map_view.layered.map.layers.layer_of_mut(id)?))
    }

    /// What the engine keeps of the file of model layer `id`
    fn model_source(&self, id: u32) -> Option<&ModelSource> {
        self.model_sources
            .iter()
            .find_map(|(layer, source)| (*layer == id).then_some(source))
    }

    /// The instances a layer of placed things chose for model layer `id` (`city::placed`)
    pub(crate) fn set_placed_instances(&mut self, id: u32, instances: Vec<Instance>) {
        if let Some((source, held)) = self.model_mut(id) {
            source.instances_given = true;
            held.models.set_instances(instances);
        }
    }

    /// Before the layers update: what arrived of each model layer's file taken into its layer. Whether a file is
    /// still to come: the map still loading
    pub(crate) fn receive_models(&mut self) -> bool {
        let gpu = self.shared.memory.clone();
        let mut loading = false;

        for (id, source) in &mut self.model_sources {
            if let Some(held) = self.map_view.layered.map.layers.layer_of_mut(*id) {
                source.receive(&*gpu, held);
            }
            loading |= source.loading;
        }

        loading
    }
}

#[wasm_bindgen]
impl Engine {
    /// A layer of a model file at `url` (resolved against the page, or a `blob:` URL of the page's bytes): a glTF
    /// binary, or a COLLADA document (`format` `"collada"`, its textures next to it), loaded by the map's model tasks
    /// (`setTasks`), its instances to come (`setModelInstances`), placed at the map's time (`setMapTime`);
    /// `altitude_reference` `"sea"`: their altitudes above the ellipsoid, else above the relief. `built_in`: a model
    /// isard makes in place of a file (`placed::models::BuiltInModel::of`: a tree, a street lamp, street furniture), a
    /// tree's `colors` its trunk's then its crown's (linear RGBA; not numbers: its own). A model that fails to load or decode, or a format or
    /// a built-in model not known, leaves the layer empty. This export and `TaskHost.start`, with their
    /// `format` as a string, leave this binding with slice 8 (the engine and the map, `docs/contribute/target.md`)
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
        let mut layer = HeldModels::new(&*self.shared.memory, ModelLayer::new(Vec::new(), ground));
        let source = ModelSource {
            url,
            inbox: Rc::default(),
            loading: true,
            instances_given: false,
            file_place: None,
            #[cfg(target_arch = "wasm32")]
            ifc: JsValue::UNDEFINED,
        };

        layer.models.place_at(self.map_view.layered.map.time);

        if let Some(name) = built_in {
            return self.add_built_in_models((layer, source), &name, colors.as_deref());
        }

        let url = source.url.clone();
        let id = self.add_layer(Box::new(layer));

        self.model_sources.push((id, source));

        let loading = isard_layers::city::models::file::ModelFormat::of(format.as_deref())
            .and_then(|format| self.map_view.layered.model_files.load(id, &url, format));

        if let Err(e) = loading {
            self.model_failed(id, &e);
        }

        id
    }

    /// The layer of a model isard makes (`BuiltInModel`), its mesh made here and put in the GPU's memory by the next
    /// frame, as a decoded file's
    fn add_built_in_models(
        &mut self,
        (layer, source): (HeldModels, ModelSource),
        name: &str,
        colors: Option<&[f32]>,
    ) -> u32 {
        let inbox = source.inbox.clone();
        let id = self.add_layer(Box::new(layer));

        self.model_sources.push((id, source));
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
            mesh: Box::new(model.mesh(colors)),
            images: Vec::new(),
            storey: None,
            last: true,
        });
        (self.map_view.redraw)();

        id
    }

    /// Lights at night the part of a model layer's model from `from` metres up (a street lamp's head) in `r, g, b`;
    /// `from` not a number: none
    #[wasm_bindgen(js_name = setModelGlow)]
    pub fn set_model_glow(&mut self, id: u32, from: f32, r: f32, g: f32, b: f32) {
        if let Some(layer) = self.layer_mut::<HeldModels>(id) {
            layer.models.glow = (!from.is_nan()).then_some(Glow { from, color: [r, g, b] });
            (self.map_view.redraw)();
        }
    }

    /// Highlights the feature `feature` of a model layer's model (an IFC model's element) in `r, g, b`; `feature` not a
    /// number: none
    #[wasm_bindgen(js_name = setModelHighlight)]
    pub fn set_model_highlight(&mut self, id: u32, feature: f32, r: f32, g: f32, b: f32) {
        if let Some(layer) = self.layer_mut::<HeldModels>(id) {
            layer.models.highlight = (!feature.is_nan()).then_some(Highlight {
                feature,
                color: [r, g, b],
            });
            (self.map_view.redraw)();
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
        if let Some((source, held)) = self.model_mut(id) {
            source.set_instances(held, instances.as_deref());
            (self.map_view.redraw)();
        }
    }

    /// Shows an IFC model layer's storeys from the lowest up to `up_to` (an index of its summary's `storeys`), the
    /// primitives of those above not drawn; undefined: all
    #[wasm_bindgen(js_name = setModelStoreys)]
    pub fn set_model_storeys(&mut self, id: u32, up_to: Option<u32>) {
        if let Some(layer) = self.layer_mut::<HeldModels>(id) {
            layer.models.set_storeys_up_to(up_to);
            (self.map_view.redraw)();
        }
    }

    /// Instances of a model layer moving along paths: `indices` the instance of each path, `times` (ms) and `points`
    /// (longitude, latitude, altitude) of every path in turn, `lengths` the points of each; placed at the map's time
    /// last given (`setMapTime`)
    #[wasm_bindgen(js_name = setModelPaths)]
    pub fn set_model_paths(&mut self, id: u32, indices: &[u32], times: &[f64], points: &[f64], lengths: &[u32]) {
        if let Some(layer) = self.layer_mut::<HeldModels>(id) {
            layer.models.set_paths(indices, Path::parse(times, points, lengths));
            (self.map_view.redraw)();
        }
    }

    /// Where an instance of a model layer stands: longitude, latitude, altitude, heading (none for another)
    #[wasm_bindgen(js_name = modelInstance)]
    pub fn model_instance(&self, id: u32, index: usize) -> Option<Vec<f64>> {
        let instance = self.layer::<HeldModels>(id)?.models.instances().get(index)?;

        Some(vec![instance.lon, instance.lat, instance.altitude, instance.heading])
    }

    /// Plays clip `clip` of a model layer's model (by its name, else its first), `speed` seconds of it a second,
    /// looping over its length: on the frames' time from `since` (ms, `performance.now()`'s clock: the page keeps it
    /// across a new engine), or at the map's time (`setMapTime`) if `clock`; none: the model at rest
    #[wasm_bindgen(js_name = setModelAnimation)]
    pub fn set_model_animation(&mut self, id: u32, clip: Option<String>, speed: f64, clock: bool, since: f64) {
        if let Some(layer) = self.layer_mut::<HeldModels>(id) {
            layer.models.set_animation(clip.map(|clip| Animation {
                clip,
                speed,
                clock,
                since,
            }));
            (self.map_view.redraw)();
        }
    }

    /// The map's time (ms since 1970): the instances of every model layer placed where their paths are then, a clip
    /// following the clock moved there; kept for the model layers added after. One call a change of the time for all
    /// of them
    #[wasm_bindgen(js_name = setMapTime)]
    pub fn set_map_time(&mut self, time: f64) {
        let mut moved = false;

        self.map_view.layered.map.time = time;
        self.flows_at_map_time(time);
        for (_, slot) in self.map_view.layered.map.layers.iter_mut() {
            if let Some(models) = slot.as_any_mut().and_then(|layer| layer.downcast_mut::<HeldModels>()) {
                moved |= models.models.place_at(time);
            }
        }
        if moved {
            (self.map_view.redraw)();
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Engine {
    /// The model of layer `id` a worker decoded (`taskArrived`), as the threads hand a model over natively:
    /// its mesh in words (`Mesh::to_words`), put in the GPU's memory by the next frame. `images`: those of a glTF
    /// binary, prepared by the worker (one per index of the mesh's images: an `ImageBitmap`, a `CompressedTexture`,
    /// or null), closed if the layer is gone; none for a COLLADA document, whose images the browser then decodes
    pub(crate) fn model_arrived(&mut self, id: u32, words: &[u64], images: Option<&js_sys::Array>) {
        self.map_view.layered.model_files.arrived(id);
        let Some(images) = images.map(prepared_images) else {
            return self.words_arrived(id, words, None, true);
        };
        let mesh = match Mesh::from_words(words) {
            Ok(mesh) => mesh,
            Err(e) => return self.model_failed(id, &e),
        };
        let Some(source) = self.model_source(id) else {
            return;
        };

        source.inbox.borrow_mut().push(Arriving {
            mesh: Box::new(mesh),
            images,
            storey: None,
            last: true,
        });
        (self.map_view.redraw)();
    }

    /// One storey of the IFC model of layer `id` the worker meshed (`taskArrived`), its primitives in words
    /// (`Mesh::to_words`, about the first storey's anchor), added by the next frame to the storeys before it; `storey`
    /// its index in the summary's storeys; `ifc` the summary (`IfcFile.summary`, parsed), with the first storey only:
    /// its place the model's instance when the page gives none, the rest given back by `modelIfc` and `modelFeature`;
    /// `last`: the file's last storey, the layer no longer loading
    pub(crate) fn ifc_storey_arrived(&mut self, id: u32, words: &[u64], storey: u32, ifc: JsValue, last: bool) {
        if last {
            self.map_view.layered.model_files.arrived(id);
        }
        let Some((source, held)) = self.model_mut(id) else {
            return;
        };
        if !ifc.is_undefined() {
            web::take_ifc(source, held, ifc);
        }
        self.words_arrived(id, words, Some(storey), last);
    }

    /// A model of layer `id` in words (`Mesh::to_words`), or one storey of it: its images decoded by the browser, then
    /// put in the layer's inbox for the next frame
    fn words_arrived(&mut self, id: u32, words: &[u64], storey: Option<u32>, last: bool) {
        let mesh = match Mesh::from_words(words) {
            Ok(mesh) => mesh,
            Err(e) => return self.model_failed(id, &e),
        };
        let Some(source) = self.model_source(id) else {
            return;
        };
        let (inbox, redraw) = (source.inbox.clone(), self.map_view.redraw.clone());

        isard_system::platform::spawn(async move {
            let mut images: MeshImages = Vec::with_capacity(mesh.images.len());

            for (bytes, mime) in &mesh.images {
                images.push(web::decode_image(bytes, mime).await);
            }
            inbox.borrow_mut().push(Arriving {
                mesh: Box::new(mesh),
                images,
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
        self.map_view.layered.model_files.set_host(host);
    }

    /// The model files the threads finished, each layer's images then decoded by the application's decoder (as it
    /// answers later) and put in the GPU's memory by the frame after
    pub(crate) fn take_model_files(&mut self) {
        for (id, decoded) in self.map_view.layered.model_files.finished() {
            let mut mesh = match decoded {
                Ok(mesh) => mesh,
                Err(e) => {
                    self.model_failed(id, &e);
                    continue;
                }
            };
            let Some(source) = self.model_source(id) else {
                continue;
            };
            let (inbox, redraw) = (source.inbox.clone(), self.map_view.redraw.clone());

            let encoded = std::mem::take(&mut mesh.images);
            let given = Box::new(move |images| {
                inbox.borrow_mut().push(Arriving {
                    mesh: Box::new(mesh),
                    images,
                    storey: None,
                    last: true,
                });
                redraw();
            });

            isard_layers::city::native::decode_images(encoded, given);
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
        self.model_source(id)
            .map_or(JsValue::UNDEFINED, |source| source.ifc.clone())
    }

    /// The element `index` of an IFC model layer (`hit.index` of a pick): its IFC class, name and storey
    /// (`IfcElement`, its properties read by the worker keeping its file); undefined for another model or index
    #[wasm_bindgen(js_name = modelFeature, unchecked_return_type = "IfcElement | undefined")]
    #[must_use]
    pub fn model_feature(&self, id: u32, index: u32) -> JsValue {
        self.model_source(id)
            .and_then(|source| js_sys::Reflect::get(&source.ifc, &"elements".into()).ok())
            .filter(js_sys::Array::is_array)
            .map_or(JsValue::UNDEFINED, |elements| js_sys::Array::from(&elements).get(index))
    }
}

impl Engine {
    /// The model of layer `id` could not be loaded or decoded: `message` reported, the layer left empty (nothing said
    /// for a layer removed meanwhile, whose request was aborted)
    pub(crate) fn model_failed(&mut self, id: u32, message: &str) {
        self.map_view.layered.model_files.arrived(id);
        if let Some((source, _)) = self.model_mut(id) {
            source.loading = false;
            isard_system::platform::error(&format!("Model {}: {message}", source.url));
        }
    }
}
