//! The model layer on wgpu: its page API and its loading. The layer itself, without a GPU, is the scene's
//! (`isard_scene::city::models`), drawn from its list by `render::draw` (`Material::Models`, its pipelines made from
//! its description: `Pipelines`). The file is fetched and decoded like a 3D Tiles tile: in a browser in the decoding
//! workers' 3D Tiles module (meshopt, quantization, Draco and KTX2) when there is a pool, else here, its images decoded
//! by the browser; natively here, through the application's network and image decoder (`host::native`: no Draco nor
//! KTX2). Its images are made textures of the GPU's memory, mipmapped.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::Shared;
use crate::render::draw::steps::Steps;
use isard_core::city::models::Instance;
use isard_core::city::models::paths::Path;
#[cfg(not(target_arch = "wasm32"))]
use isard_core::draw::gpu::Gpu as _;
use isard_core::draw::material::{ModelPart, ModelVertices};
use isard_core::draw::{DrawList, Material, Pass};
use isard_scene::city::meshes::Mesh as SceneMesh;
pub use isard_scene::city::models::ModelLayer as SceneModels;
use isard_scene::city::models::{PALETTE, PrimitiveUniforms};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::LazyLock;
#[cfg(not(target_arch = "wasm32"))]
use tiles3d::decode;
use tiles3d::decode::Mesh;
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
use web::textures;

/// The models' materials: each vertex buffers', textured or not and glass or not in the frame; their glow, picking and
/// depth
static MATERIALS: LazyLock<Vec<Material>> = LazyLock::new(|| {
    let mut materials = Vec::new();

    for vertices in [ModelVertices::Plain, ModelVertices::Featured, ModelVertices::Skinned] {
        for (textured, glass) in [(false, false), (true, false), (false, true), (true, true)] {
            materials.push(Material::Models {
                vertices,
                textured,
                glass,
                part: ModelPart::Seen,
            });
        }
        for part in [ModelPart::Lit, ModelPart::All, ModelPart::Shadow] {
            materials.push(Material::Models {
                vertices,
                textured: false,
                glass: false,
                part,
            });
        }
    }

    materials
});

/// The pipelines of the engine's model layers, made with the first, and the layouts of their groups
pub struct Pipelines {
    /// Group 2: a primitive's slot of uniforms (a dynamic offset), the sampler, the palette
    pub layout: wgpu::BindGroupLayout,
    /// Group 3: a primitive's image (binding 1), and the group of a white texel for those without
    pub image_layout: wgpu::BindGroupLayout,
    pub white: wgpu::BindGroup,
    /// The sampler of the images: linear, mipmapped
    pub sampler: wgpu::Sampler,
    pub(crate) steps: Steps,
}

impl Pipelines {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("models"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(size_of::<PrimitiveUniforms>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(PALETTE as u64),
                    },
                    count: None,
                },
            ],
        });
        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("models image"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout =
            shared.pipeline_layout(device, "models", &[&shared.overlay_layout, &layout, &image_layout]);
        let white = texel(device, queue);

        Self {
            white: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("models, white"),
                layout: &image_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&white),
                }],
            }),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("models"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
            steps: Steps::new(device, shared, pipeline_layout, ("models", &MATERIALS)),
            layout,
            image_layout,
        }
    }

    /// The pipelines of the engine's model layers, made with the first
    fn of(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Rc<Self> {
        shared
            .materials
            .models
            .get_or_init(|| Rc::new(Self::new(device, queue, shared)))
            .clone()
    }
}

/// A white texel: the image of a primitive without one
fn texel(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    use wgpu::util::DeviceExt as _;

    device
        .create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("white"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255; 4],
        )
        .create_view(&wgpu::TextureViewDescriptor::default())
}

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
type Images = Vec<Option<crate::host::native::Image>>;
#[cfg(target_arch = "wasm32")]
type Images = Vec<Option<web_sys::ImageBitmap>>;

/// The scene's model layer (which it derefs to), its file loading
pub struct ModelLayer {
    scene: SceneModels,
    url: String,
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
    /// Starts loading `url`; `redraw` is called when the model arrives
    fn new(engine: &Engine, url: String, (instances, ground): (Vec<Instance>, bool)) -> Self {
        // The models' pipelines made with the first layer drawing them
        Pipelines::of(&engine.gpu.device, &engine.gpu.queue, &engine.shared);

        let mut layer = Self {
            scene: SceneModels::new(&engine.shared.memory, (instances, ground)),
            url,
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
                Ok(bytes) => match decode::decode(&bytes, &glam::DMat4::IDENTITY, true, &[], &[]) {
                    Ok(mesh) => {
                        let mut images = Vec::with_capacity(mesh.images.len());

                        for (bytes, _) in &mesh.images {
                            images.push(crate::host::native::decode_file_image(bytes.to_vec()).await);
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
                let reach = SceneMesh::reach(
                    mesh.anchor,
                    mesh.primitives
                        .iter()
                        .flat_map(|p| p.positions.as_chunks::<3>().0.iter().copied()),
                );
                let rig = mesh.rig.take();

                Ok((SceneMesh::of_decoded(memory, &mesh, images), rig, reach))
            }
            #[cfg(target_arch = "wasm32")]
            Arrival::Worker(tile) => self.decoded(frame, &tile),
            Arrival::Failed(e) => Err(e),
        };

        self.loading = Loading::Done;
        match ready {
            Ok((mesh, rig, reach)) => self.scene.set_mesh(mesh, rig, reach),
            Err(e) => crate::host::error(&format!("Model {}: {e}", self.url)),
        }
    }
}
/// A mesh's images made textures of the GPU's memory, mipmapped, and their bytes there
#[cfg(not(target_arch = "wasm32"))]
fn textures(url: &str, frame: &Frame, images: Images) -> Vec<Option<(isard_core::draw::gpu::Image, usize)>> {
    images
        .into_iter()
        .map(|image| {
            let image = image?;
            let (width, height) = image.dimensions();
            let made = frame
                .shared
                .memory
                .image(image.pixels(), (width, height), true)
                .inspect_err(|e| crate::host::error(&format!("Model {url}: {e}")))
                .ok()?;

            // RGBA8, its mipmaps a third more
            Some((made, (width * height) as usize * 4 * 4 / 3))
        })
        .collect()
}

impl Layer for ModelLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.receive(frame);
        if !matches!(self.loading, Loading::Done) {
            return true;
        }
        self.scene.prepare(&frame.scene());

        false
    }

    fn draws(&self) -> Option<(&DrawList, &dyn crate::render::draw::Resources)> {
        Some((self.scene.list(), &self.scene))
    }

    fn drape(&self) -> Option<u32> {
        self.scene.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        self.scene.list().passes.has(Pass::Pick)
    }

    fn solid(&self) -> bool {
        true
    }
}

#[wasm_bindgen]
impl Engine {
    /// A glTF / GLB model (its URL, a `blob:` one for data of the page) drawn at each instance of `instances`
    /// (`isard_core::city::models::INSTANCE_NUMBERS` numbers each: longitude, latitude, altitude, heading, pitch, roll in degrees,
    /// scale); `ground`: altitudes above the relief, else above the ellipsoid. A model that fails to load or decode
    /// leaves the layer empty
    #[wasm_bindgen(js_name = addModels)]
    pub fn add_models(&mut self, url: String, instances: &[f64], ground: bool) -> u32 {
        let layer = ModelLayer::new(self, url, (Instance::parse(instances), ground));

        self.add_layer(Box::new(layer))
    }

    /// Lights at night the part of a model layer's model from `from` metres up (a street lamp's head) in `r, g, b`;
    /// `from` not a number: none
    #[wasm_bindgen(js_name = setModelGlow)]
    pub fn set_model_glow(&mut self, id: u32, from: f32, r: f32, g: f32, b: f32) {
        if let Some(layer) = self.layer_mut::<ModelLayer>(id) {
            layer.glow = (!from.is_nan()).then_some((from, [r, g, b]));
            (self.redraw)();
        }
    }

    /// Highlights the feature `feature` of a model layer's model (an IFC model's element) in `r, g, b`; `feature` not a
    /// number: none
    #[wasm_bindgen(js_name = setModelHighlight)]
    pub fn set_model_highlight(&mut self, id: u32, feature: f32, r: f32, g: f32, b: f32) {
        if let Some(layer) = self.layer_mut::<ModelLayer>(id) {
            layer.highlight = (!feature.is_nan()).then_some((feature, [r, g, b]));
            (self.redraw)();
        }
    }

    /// Replaces the instances of a model layer (as for `addModels`) and the reference of their altitudes
    #[wasm_bindgen(js_name = setModelInstances)]
    pub fn set_model_instances(&mut self, id: u32, instances: &[f64], ground: bool) {
        if let Some(layer) = self.layer_mut::<ModelLayer>(id) {
            layer.set_instances(Instance::parse(instances), ground);
            (self.redraw)();
        }
    }

    /// Instances of a model layer moving along paths: `indices` the instance of each path, `times` (ms) and `points`
    /// (longitude, latitude, altitude) of every path in turn, `lengths` the points of each; placed at `setModelTime`
    #[wasm_bindgen(js_name = setModelPaths)]
    pub fn set_model_paths(&mut self, id: u32, indices: &[u32], times: &[f64], points: &[f64], lengths: &[u32]) {
        if let Some(layer) = self.layer_mut::<ModelLayer>(id) {
            let headings: Vec<f64> = layer.instances.iter().map(|i| i.heading).collect();
            let paths = indices
                .iter()
                .zip(Path::parse(times, points, lengths))
                .map(|(&i, path)| (i as usize, path, headings.get(i as usize).copied().unwrap_or(0.0)))
                .collect();

            layer.set_paths(paths);
        }
    }

    /// Where an instance of a model layer stands: longitude, latitude, altitude, heading (none for another)
    #[wasm_bindgen(js_name = modelInstance)]
    pub fn model_instance(&self, id: u32, index: usize) -> Option<Vec<f64>> {
        let instance = self.layer::<ModelLayer>(id)?.instances.get(index)?;

        Some(vec![instance.lon, instance.lat, instance.altitude, instance.heading])
    }

    /// Plays clip `clip` of a model layer's model (by its name, else its first) at `seconds` of it, looping over its
    /// length; none: the model at rest
    #[wasm_bindgen(js_name = setModelAnimation)]
    pub fn set_model_animation(&mut self, id: u32, clip: Option<String>, seconds: f64) {
        if let Some(layer) = self.layer_mut::<ModelLayer>(id) {
            layer.animation = clip.map(|clip| (clip, seconds));
            (self.redraw)();
        }
    }

    /// The time (ms) the instances of a model layer stand at along their paths
    #[wasm_bindgen(js_name = setModelTime)]
    pub fn set_model_time(&mut self, id: u32, time: f64) {
        if let Some(layer) = self.layer_mut::<ModelLayer>(id)
            && layer.place_at(time)
        {
            (self.redraw)();
        }
    }
}
