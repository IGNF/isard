//! Models: a glTF / GLB mesh drawn at many positions, in one instanced draw per primitive. The file is fetched and
//! decoded like a 3D Tiles tile (in the decoding workers' 3D Tiles module: meshopt, quantization, Draco and KTX2),
//! uploaded once (`tiles3d::gpu`). The instances are uploaded once too (until they or the relief under them change):
//! each one's Mercator offset from the layer's origin, its altitude and its model matrix (`isard_core::city::models`); the vertex
//! shader puts each in its east-north-up frame where the view shows it (`models.wgsl`), so a moving view costs the CPU
//! nothing per instance. The glow at night and the picking go with the engine's passes.
//!
//! A raster layer draped on it (`setDrape`) colors the faces looking up, or every face, as on the 3D Tiles: read
//! through the overlay's page table over the instances' footprint (`Overlay::prepare_draped`).

use crate::engine::Engine;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::draw::groups::Described;
use crate::render::layers::tiles3d::draw::{FEATURE, MESH};
use crate::render::layers::tiles3d::fetch::{
    abort_in_worker, close, close_decoded, decode_images, fetch_bytes, get_array, js_get, load_in_worker,
};
use crate::render::layers::tiles3d::gpu::{GpuMesh, GpuPrimitive, Upload, upload, upload_decoded};
use crate::render::layers::tiles3d::next_request;
use crate::render::shaders::{self, Shader};
use crate::render::shared::draped::DrapeStyle;
use crate::render::shared::overlay::{DRAPE_MARGIN, Overlay};
use crate::render::{Clippable, Shared};
use glam::{DMat4, DVec2, DVec3};
use isard_core::city::models::paths::Path;
use isard_core::city::models::{INSTANCE_FLOATS, Instance, footprint, instance_data, origin_of, visible};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use tiles3d::decode::{self, Mesh, Rig};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

/// Bytes between the slots of the primitives' uniforms (WebGPU's offset alignment)
const SLOT: usize = 256;
/// An instance's attributes (`INSTANCE_FLOATS`): its offset and altitude, the columns of its model matrix, its offset's
/// low part, its latitude's and longitude's cosine and sine
const INSTANCE: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    3 => Float32x3, 4 => Float32x3, 5 => Float32x3, 6 => Float32x3, 7 => Float32x3, 8 => Float32x2, 9 => Float32x4
];
const _: () = assert!(INSTANCE_FLOATS == 21);
/// Bytes of an instance in the buffer
const INSTANCE_BYTES: u64 = (INSTANCE_FLOATS * 4) as u64;
/// The skin of a vertex of a model with animations (`tiles3d::vertices::skin`): its palette entries, their weights, its
/// feature
const SKIN: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![10 => Uint16x4, 11 => Unorm16x4, 2 => Float32];
const _: () = assert!(tiles3d::vertices::SKIN_STRIDE == 20);
/// Bytes of the palette (`models.wgsl`'s `palette`: three rows of four floats an entry)
const PALETTE: usize = tiles3d::decode::MAX_JOINTS * 48;

/// A primitive's uniforms (`models.wgsl`'s `Primitive`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PrimitiveUniforms {
    color: [f32; 4],
    highlight: [f32; 4],
    pick: [f32; 4],
    glow: [f32; 4],
}

/// The pipelines of the engine's model layers, made with the first: without and with features; those of the models
/// with animations made with the first of them; the 3D Tiles' for the textures (their group's layout, the white
/// texel, the sampler)
pub struct Pipelines {
    /// Group 2: a primitive's uniforms (a dynamic offset), the sampler, the palette
    layout: wgpu::BindGroupLayout,
    draws: Clippable<Draws>,
    skinned: std::cell::OnceCell<Clippable<Draws>>,
    make_skinned: Box<dyn Fn() -> Clippable<Draws>>,
    /// The palette of the models without animations (never read)
    still: wgpu::Buffer,
    tiles3d: Rc<crate::render::layers::tiles3d::draw::Pipelines>,
}

/// The pipelines of the models' draws, by [variant][textured]: the variants their vertex entry points and buffers
/// (without and with features; skinned)
struct Draws {
    meshes: Vec<[wgpu::RenderPipeline; 2]>,
    /// The translucent primitives' (glass), by [variant][textured]: drawn after the others, their depth tested but not
    /// written, so that they hide nothing behind them nor fight between their two faces
    glass: Vec<[wgpu::RenderPipeline; 2]>,
    /// The picking pass's, by [variant]
    pick: Vec<wgpu::RenderPipeline>,
    /// Their depth alone, into a scene's depth (the sun's map, the camera's), by [variant]
    depth: Vec<wgpu::RenderPipeline>,
    /// Their glow at night, added on the faces drawn, by [variant]
    lights: Vec<wgpu::RenderPipeline>,
}

/// A vertex entry point of `models.wgsl` and its vertex buffers
type Variant = (&'static str, Vec<Option<wgpu::VertexBufferLayout<'static>>>);

impl Pipelines {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Self {
        let tiles3d = crate::render::layers::tiles3d::draw::Pipelines::of(device, queue, shared);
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
        let module = shaders::module(device, &Shader::Models);
        let pipeline_layout = shared.pipeline_layout(
            device,
            "models",
            &[&shared.overlay_layout, &layout, &tiles3d.image_layout],
        );
        let buffer = |array_stride, step_mode, attributes| wgpu::VertexBufferLayout {
            array_stride,
            step_mode,
            attributes,
        };
        let mesh = buffer(20, wgpu::VertexStepMode::Vertex, &MESH[..]);
        let instances = buffer(INSTANCE_BYTES, wgpu::VertexStepMode::Instance, &INSTANCE[..]);
        let features = buffer(4, wgpu::VertexStepMode::Vertex, &FEATURE[..]);
        let skin = buffer(
            tiles3d::vertices::SKIN_STRIDE as u64,
            wgpu::VertexStepMode::Vertex,
            &SKIN[..],
        );
        let variants: [Variant; 2] = [
            ("vertex_plain", vec![Some(mesh.clone()), Some(instances.clone())]),
            (
                "vertex",
                vec![Some(mesh.clone()), Some(instances.clone()), Some(features)],
            ),
        ];
        let skinned: Rc<[Variant]> = Rc::new([("vertex_skinned", vec![Some(mesh), Some(instances), Some(skin)])]);
        let targets = [false, true].map(|pick| (shared.color_target(pick), shared.multisample(pick)));
        let format = shared.format;
        let made = Rc::new((device.clone(), module, pipeline_layout));
        let draws = move |variants: Rc<[Variant]>| {
            let (made, targets) = (made.clone(), targets.clone());

            Clippable::new(move |clipped| {
                let (device, module, layout) = &*made;

                Draws::new(device, (module, layout), &variants, (&targets, format), clipped)
            })
        };
        let skinned_draws = draws.clone();
        let still = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("models palette"),
            size: PALETTE as u64,
            usage: wgpu::BufferUsages::UNIFORM,
            mapped_at_creation: false,
        });

        Self {
            layout,
            draws: draws(Rc::new(variants)),
            skinned: std::cell::OnceCell::new(),
            make_skinned: Box::new(move || skinned_draws(skinned.clone())),
            still,
            tiles3d,
        }
    }

    /// The draws of the models with animations, made when first asked
    fn skinned(&self, clipped: bool) -> &Draws {
        self.skinned.get_or_init(|| (self.make_skinned)()).get(clipped)
    }

    /// The pipelines of the engine's model layers, made with the first
    fn of(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Rc<Self> {
        shared
            .models
            .get_or_init(|| Rc::new(Self::new(device, queue, shared)))
            .clone()
    }
}

impl Draws {
    /// The draws' pipelines for each of `variants`, `clipped` cut by the clipping volume; `targets` the frame's and the
    /// picking pass's (color, multisampling), `format` the frame's
    fn new(
        device: &wgpu::Device,
        (module, pipeline_layout): (&wgpu::ShaderModule, &wgpu::PipelineLayout),
        variants: &[Variant],
        (targets, format): (
            &[(wgpu::ColorTargetState, wgpu::MultisampleState); 2],
            wgpu::TextureFormat,
        ),
        clipped: bool,
    ) -> Self {
        // `textured` None: into the picking pass, else the frame; `write`: their depth written (not the glass's)
        let pipeline = |(vertex, buffers): &Variant, textured: Option<bool>, write: bool| {
            let pick = textured.is_none();
            let constants = [
                ("TEXTURED", if textured == Some(true) { 1.0 } else { 0.0 }),
                crate::render::clip_constant(clipped),
            ];
            let (target, multisample) = &targets[usize::from(pick)];

            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("models"),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(*vertex),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(if pick { "fragment_pick" } else { "fragment" }),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &constants,
                        ..Default::default()
                    },
                    targets: &[Some(target.clone())],
                }),
                primitive: wgpu::PrimitiveState::default(),
                // The models hide one another and what is drawn after them, and are hidden by the hills
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: crate::gpu::DEPTH,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: *multisample,
                multiview_mask: None,
                cache: None,
            })
        };

        Self {
            meshes: variants
                .iter()
                .map(|v| [false, true].map(|textured| pipeline(v, Some(textured), true)))
                .collect(),
            glass: variants
                .iter()
                .map(|v| [false, true].map(|textured| pipeline(v, Some(textured), false)))
                .collect(),
            pick: variants.iter().map(|v| pipeline(v, None, true)).collect(),
            lights: variants
                .iter()
                .map(|(vertex, buffers)| {
                    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("model lights"),
                        layout: Some(pipeline_layout),
                        vertex: wgpu::VertexState {
                            module,
                            entry_point: Some(*vertex),
                            compilation_options: wgpu::PipelineCompilationOptions::default(),
                            buffers,
                        },
                        fragment: Some(wgpu::FragmentState {
                            module,
                            entry_point: Some("fragment_lights"),
                            compilation_options: wgpu::PipelineCompilationOptions {
                                constants: &[crate::render::clip_constant(clipped)],
                                ..Default::default()
                            },
                            targets: &[Some(wgpu::ColorTargetState {
                                format,
                                blend: Some(crate::render::ADD),
                                write_mask: wgpu::ColorWrites::ALL,
                            })],
                        }),
                        primitive: wgpu::PrimitiveState::default(),
                        depth_stencil: Some(crate::render::lights_depth()),
                        multisample: targets[0].1,
                        multiview_mask: None,
                        cache: None,
                    })
                })
                .collect(),
            depth: variants
                .iter()
                .map(|(vertex, buffers)| {
                    crate::render::depth_pipeline(
                        device,
                        pipeline_layout,
                        (module, vertex, "fragment_clip_depth", clipped),
                        buffers,
                        wgpu::PrimitiveState::default(),
                        wgpu::StencilState::default(),
                    )
                })
                .collect(),
        }
    }
}

enum Arrival {
    /// Decoded on this thread (no loader)
    Mesh(Box<Mesh>, Vec<Option<web_sys::ImageBitmap>>),
    /// Decoded by a worker: `{ anchor, primitives }`
    Decoded(JsValue),
    Failed(String),
}

enum Model {
    /// The request number, and the controller of a download on this thread
    Loading(u32, Option<web_sys::AbortController>),
    Ready(Box<GpuMesh>),
    Failed,
}

/// What the instances' buffer was made for: the instances (their version), the relief under them (its altitudes'
/// generation and exaggeration) and the mesh's anchor
type DataKey = [u64; 6];

/// The instances a view can show (`isard_core::city::models::visible`), drawn in its passes in place of all: the view they were
/// picked for, the instances' buffer they were picked from, where they are in the buffer and how many
struct Seen {
    view: DMat4,
    key: Option<DataKey>,
    first: u32,
    count: u32,
}

/// Altitudes by position (longitude, latitude bits), metres before exaggeration (None: no relief there)
type KnownAltitudes = HashMap<[u64; 2], Option<f64>>;

/// A model layer: one glTF / GLB file (loading, ready or failed) drawn at every instance
pub struct ModelLayer {
    url: String,
    model: Model,
    inbox: Rc<RefCell<Option<Arrival>>>,
    /// The decoding workers' pool (`load`, `abort`), if any
    loader: Option<JsValue>,
    /// Where the model stands
    pub instances: Vec<Instance>,
    /// The instances moving along paths (`setModelPaths`): their index, their path and their heading from it (the
    /// instance's own, added to the path's bearing)
    paths: Vec<(usize, Path, f64)>,
    /// Altitudes above the relief (else above the ellipsoid)
    pub ground: bool,
    /// The glow at night: the part of the model it lights, metres from its foot up, and its light (none: no glow,
    /// `setModelGlow`; drawn with the engine's passes)
    pub glow: Option<(f32, [f32; 3])>,
    /// The feature highlighted and its color (`setModelHighlight`)
    pub highlight: Option<(f32, [f32; 3])>,
    /// The raster layer draped on its faces (`setDrape`)
    pub drape: Option<DrapeStyle>,
    /// How far the model's vertices reach from its foot (metres at scale 1): the instances' footprint, which the
    /// drape's table covers
    reach: f64,
    pipelines: Rc<Pipelines>,
    overlay: Overlay,
    /// The instances (`instance_data`), their origin, and what they were made for; in the buffer, all of them, then
    /// those the camera can show, then those the sun can (`seen`)
    buffer: Option<wgpu::Buffer>,
    data: Vec<f32>,
    seen: [Option<Seen>; 2],
    origin: DVec2,
    /// The instances' footprint (Mercator, `reach` around each)
    extent: (DVec2, DVec2),
    uploaded: Option<DataKey>,
    /// Bumped when the instances change: the buffer made before is no longer theirs
    version: u64,
    /// The relief's altitude under each instance (metres, before exaggeration), read again when the relief loads more
    /// (its generation) or the instances change: looked up once, not at every frame
    heights: Option<(u64, Vec<Option<f64>>)>,
    /// The altitudes looked up so far by position, for the relief's generation they were read at: instances set again
    /// (trees following the camera) keep those of the positions still there
    known: (u64, KnownAltitudes),
    /// The primitives' uniforms, a slot each, and their group (2)
    uniforms: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    /// The model's animations (`setModelAnimation`), their palette on the GPU, the clip played and its time
    /// (seconds; none: at rest), the clip and time the palette was posed at
    rig: Option<Rig>,
    palette: Option<wgpu::Buffer>,
    pub animation: Option<(String, f64)>,
    posed: Option<(Option<usize>, u64)>,
    redraw: Rc<dyn Fn()>,
}

impl ModelLayer {
    /// Starts loading `url` (in the decoding workers of `loader` if any); `redraw` is called when the model arrives
    pub fn new(
        (device, queue, shared): (&wgpu::Device, &wgpu::Queue, &Shared),
        url: String,
        (instances, ground): (Vec<Instance>, bool),
        loader: Option<JsValue>,
        redraw: &Rc<dyn Fn()>,
    ) -> Self {
        let mut layer = Self {
            url,
            model: Model::Failed,
            inbox: Rc::default(),
            loader,
            instances,
            paths: Vec::new(),
            ground,
            glow: None,
            highlight: None,
            drape: None,
            reach: 0.0,
            pipelines: Pipelines::of(device, queue, shared),
            overlay: Overlay::new(&shared.memory),
            buffer: None,
            data: Vec::new(),
            seen: [None, None],
            origin: DVec2::splat(0.5),
            extent: (DVec2::splat(0.5), DVec2::splat(0.5)),
            uploaded: None,
            version: 0,
            heights: None,
            known: (0, HashMap::new()),
            uniforms: None,
            rig: None,
            palette: None,
            animation: None,
            posed: None,
            redraw: redraw.clone(),
        };

        layer.model = layer.load();

        layer
    }

    /// Starts loading the file: in a worker when there is a pool (Draco and KTX2 decoded there), else here
    fn load(&self) -> Model {
        let (inbox, redraw, url) = (self.inbox.clone(), self.redraw.clone(), self.url.clone());
        let id = next_request();
        let deliver = move |arrival| {
            *inbox.borrow_mut() = Some(arrival);
            redraw();
        };

        if let Some(loader) = &self.loader
            && let Some(promise) =
                load_in_worker(loader, id, &url, &DMat4::IDENTITY, (true, false, false, false), "high")
        {
            wasm_bindgen_futures::spawn_local(async move {
                deliver(match JsFuture::from(promise).await {
                    Ok(decoded) => Arrival::Decoded(decoded),
                    Err(e) => Arrival::Failed(format!("{e:?}")),
                });
            });

            return Model::Loading(id, None);
        }

        let Ok(controller) = web_sys::AbortController::new() else {
            return Model::Failed;
        };
        let signal = controller.signal();

        wasm_bindgen_futures::spawn_local(async move {
            let arrival = match fetch_bytes(&url, Some(&signal), false, "high").await {
                Ok(bytes) => match decode::decode(&bytes, &DMat4::IDENTITY, true, &[], &[]) {
                    Ok(mesh) => {
                        let images = decode_images(&mesh).await;

                        Arrival::Mesh(Box::new(mesh), images)
                    }
                    Err(e) => Arrival::Failed(e),
                },
                Err(e) => Arrival::Failed(format!("{e:?}")),
            };

            if signal.aborted() {
                discard(arrival);
            } else {
                deliver(arrival);
            }
        });

        Model::Loading(id, Some(controller))
    }

    /// Uploads the file once it has arrived (its mipmaps drawn, the bitmaps closed once submitted)
    fn receive(&mut self, frame: &Frame) {
        let Some(arrival) = self.inbox.borrow_mut().take() else {
            return;
        };
        let mut encoder = frame
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("models") });
        let (mut scratch, mut copied) = (Vec::new(), Vec::new());
        let tiles3d = &self.pipelines.tiles3d;
        let mut up = Upload {
            device: frame.device,
            queue: frame.queue,
            mips: &tiles3d.mips,
            image_layout: &tiles3d.image_layout,
            splat_layout: &tiles3d.splat_layout,
            encoder: &mut encoder,
            scratch: &mut scratch,
            copied: &mut copied,
        };
        let uploaded = match arrival {
            Arrival::Mesh(mut mesh, images) => {
                self.rig = mesh.rig.take();

                let positions = mesh.primitives.iter().map(|p| p.positions.as_slice());

                self.reach = reach(
                    mesh.anchor,
                    positions.flat_map(|p| p.as_chunks::<3>().0.iter().copied()),
                );

                Ok(upload(&mut up, &mesh, images, frame.number, false))
            }
            Arrival::Decoded(tile) => {
                self.reach = decoded_reach(&tile);
                self.rig = js_get(&tile, "rig")
                    .dyn_into::<js_sys::Uint8Array>()
                    .ok()
                    .and_then(|bytes| {
                        Rig::from_bytes(&bytes.to_vec())
                            .inspect_err(|e| crate::host::error(&format!("Model {}: {e}", self.url)))
                            .ok()
                    });

                upload_decoded(&mut up, &tile, frame.number).map_err(|e| {
                    discard(Arrival::Decoded(tile));

                    format!("{e:?}")
                })
            }
            Arrival::Failed(e) => Err(e),
        };

        frame.queue.submit([encoder.finish()]);
        for bitmap in copied {
            bitmap.close();
        }
        self.palette = self.rig.as_ref().map(|_| {
            frame.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("models palette"),
                size: PALETTE as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        self.model = match uploaded {
            Ok(mesh) => Model::Ready(Box::new(mesh)),
            Err(e) => {
                crate::host::error(&format!("Model {}: {e}", self.url));

                Model::Failed
            }
        };
    }

    /// The instances on paths placed where they stand at `time` (ms); whether one moved
    fn place_at(&mut self, time: f64) -> bool {
        let mut moved = false;

        for (i, path, heading) in &self.paths {
            let (Some(place), Some(instance)) = (path.at(time), self.instances.get_mut(*i)) else {
                continue;
            };
            let next = Instance {
                lon: place.lon,
                lat: place.lat,
                altitude: place.altitude,
                heading: place.heading + heading,
                ..*instance
            };

            moved |= next != *instance;
            *instance = next;
        }
        if moved {
            self.version += 1;
            // Moved: the relief under them looked up again (the positions seen so far kept, `known`)
            self.heights = None;
        }

        moved
    }

    /// The palette posed at the clip and time played (at rest without), and the vertices of the primitives with
    /// morph targets blended at their weights then, only when they changed
    fn pose(&mut self, queue: &wgpu::Queue) {
        let (Some(rig), Some(palette)) = (&self.rig, &self.palette) else {
            return;
        };
        let (clip, seconds) = self
            .animation
            .as_ref()
            .map_or((None, 0.0), |(name, seconds)| (rig.clip(name), *seconds));
        let key = (clip, seconds.to_bits());

        if self.posed == Some(key) {
            return;
        }

        let mut rows = Vec::with_capacity(rig.joints());

        rig.pose(clip, seconds, &mut rows);
        queue.write_buffer(palette, 0, bytemuck::cast_slice(&rows));
        self.posed = Some(key);
        if rig.morphs() > 0
            && let Model::Ready(mesh) = &mut self.model
        {
            let (mut weights, mut vertices) = (Vec::new(), Vec::new());

            rig.weights(clip, seconds, &mut weights);
            for primitive in &mut mesh.primitives {
                let Some(morph) = primitive.morph.as_mut() else {
                    continue;
                };
                let Some(at) = weights.get(morph.set).filter(|w| **w != morph.blended) else {
                    continue;
                };

                decode::blend(&morph.rest, &morph.offsets, at, &mut vertices);
                queue.write_buffer(&primitive.vertices, 0, bytemuck::cast_slice(&vertices));
                morph.blended.clone_from(at);
            }
        }
    }

    /// The relief's altitude under each instance, looked up again when the relief loaded more: of the positions seen at
    /// this generation, those still there kept
    fn ground_heights(&mut self, source: &crate::render::layers::raster::RasterSource) {
        let generation = source.generation();

        if self.heights.as_ref().is_some_and(|(g, _)| *g == generation) {
            return;
        }
        if self.known.0 != generation {
            self.known = (generation, HashMap::new());
        }

        let known = &mut self.known.1;
        let under: Vec<Option<f64>> = self
            .instances
            .iter()
            .map(|instance| {
                *known
                    .entry([instance.lon.to_bits(), instance.lat.to_bits()])
                    .or_insert_with(|| source.altitude(isard_core::view::camera::mercator(instance.lon, instance.lat)))
            })
            .collect();

        // Bounded: past twice the instances, the positions no longer there are let go
        if known.len() > 2 * self.instances.len() + 1024 {
            let here: HashSet<[u64; 2]> = self
                .instances
                .iter()
                .map(|instance| [instance.lon.to_bits(), instance.lat.to_bits()])
                .collect();

            known.retain(|position, _| here.contains(position));
        }
        self.heights = Some((generation, under));
    }

    /// The instances uploaded for this frame, made again when they, the relief under them or the mesh's anchor changed
    fn upload_instances(&mut self, frame: &Frame, anchor: DVec3) {
        let relief = frame.relief.filter(|_| self.ground);

        if let Some((source, _)) = relief {
            self.ground_heights(source);
        }

        let key = [
            self.version,
            self.heights.as_ref().map_or(0, |(g, _)| *g),
            relief.map_or(0, |(_, e)| u64::from(e.to_bits())),
            anchor.x.to_bits(),
            anchor.y.to_bits(),
            anchor.z.to_bits(),
        ];

        if self.uploaded == Some(key) {
            return;
        }

        let heights = &self.heights;
        let ground = |i: usize| {
            let (_, exaggeration) = relief?;
            let (_, under) = heights.as_ref()?;

            under.get(i).copied().flatten().map(|h| h * f64::from(exaggeration))
        };
        let origin = origin_of(&self.instances);
        let data = instance_data(&self.instances, anchor, origin, ground);
        let bytes: &[u8] = bytemuck::cast_slice(&data);
        // All of them, and room for those the camera and the sun can show
        let size = 3 * bytes.len() as u64;

        if self.buffer.as_ref().is_none_or(|b| b.size() < size) {
            self.buffer = Some(frame.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("models instances"),
                size: size.next_power_of_two().max(256),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(buffer) = &self.buffer {
            frame.queue.write_buffer(buffer, 0, bytes);
        }
        self.data = data;
        self.origin = origin;
        self.uploaded = Some(key);

        let (min, max) = footprint(&self.instances, self.reach, frame.camera.body.circumference());
        let pad = DVec2::splat(DRAPE_MARGIN);

        self.extent = (min - pad, max + pad);
    }

    /// The instances the camera and the sun can show, picked again when the instances or the view changed, written in
    /// the buffer after all of them (the camera's from the instances' count on, the sun's from twice it); none written
    /// when every one is seen (all of them drawn)
    fn pick_seen(&mut self, frame: &Frame) {
        let Some(buffer) = &self.buffer else {
            return;
        };
        let count = self.instances.len();

        // Half the height of each target, device pixels: the canvas's, the sun's shadow map's
        let halves = [
            frame.camera.height * frame.pixel_ratio / 2.0,
            f64::from(isard_core::draw::shaders::SHADOW_MAP) / 2.0,
        ];

        for (slot, (view, half_height)) in [Some(frame.view), frame.sun].into_iter().zip(halves).enumerate() {
            let Some(view) = view else {
                self.seen[slot] = None;
                continue;
            };

            if self.seen[slot]
                .as_ref()
                .is_some_and(|s| s.view == view.view_proj && s.key == self.uploaded)
            {
                continue;
            }

            let data = &self.data;
            let altitude = |i: usize| data.get(i * INSTANCE_FLOATS + 2).map_or(0.0, |&a| f64::from(a));
            let shown = visible(&self.instances, &altitude, self.reach, (view, half_height));
            let first = if shown.len() == count {
                0
            } else {
                let mut compact = Vec::with_capacity(shown.len() * INSTANCE_FLOATS);

                for &i in &shown {
                    let at = i as usize * INSTANCE_FLOATS;

                    compact.extend_from_slice(data.get(at..at + INSTANCE_FLOATS).unwrap_or_default());
                }

                let first = (count * (slot + 1)) as u32;

                if !compact.is_empty() {
                    frame.queue.write_buffer(
                        buffer,
                        u64::from(first) * INSTANCE_BYTES,
                        bytemuck::cast_slice(&compact),
                    );
                }

                first
            };

            self.seen[slot] = Some(Seen {
                view: view.view_proj,
                key: self.uploaded,
                first,
                count: shown.len() as u32,
            });
        }
    }

    /// The primitives' uniforms written (their base colors, the feature highlighted), their buffer made with the mesh
    fn write_uniforms(&mut self, frame: &Frame, primitives: usize) {
        let size = (primitives.max(1) * SLOT) as u64;

        if self.uniforms.as_ref().is_none_or(|(b, _)| b.size() < size) {
            let buffer = frame.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("models"),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = frame.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("models"),
                layout: &self.pipelines.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &buffer,
                            offset: 0,
                            size: wgpu::BufferSize::new(size_of::<PrimitiveUniforms>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.pipelines.tiles3d.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self
                            .palette
                            .as_ref()
                            .unwrap_or(&self.pipelines.still)
                            .as_entire_binding(),
                    },
                ],
            });

            self.uniforms = Some((buffer, group));
        }

        let (Model::Ready(mesh), Some((buffer, _))) = (&self.model, &self.uniforms) else {
            return;
        };
        let (feature, [r, g, b]) = self.highlight.unwrap_or((-1.0, [0.0; 3]));
        let (from, glow) = self.glow.unwrap_or((f32::INFINITY, [0.0; 3]));
        let night = frame.night;
        let mut bytes = vec![0u8; mesh.primitives.len() * SLOT];

        for (k, primitive) in mesh.primitives.iter().enumerate() {
            let uniforms = PrimitiveUniforms {
                color: primitive.color,
                highlight: [feature, r, g, b],
                pick: [if mesh.feature_count > 0 { 1.0 } else { 0.0 }, night, 0.0, 0.0],
                glow: [glow[0], glow[1], glow[2], from],
            };
            let offset = k * SLOT;

            bytes[offset..offset + size_of::<PrimitiveUniforms>()].copy_from_slice(bytemuck::bytes_of(&uniforms));
        }
        frame.queue.write_buffer(buffer, 0, &bytes);
    }
}

impl Layer for ModelLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.receive(frame);

        let (anchor, primitives) = match &self.model {
            Model::Ready(mesh) => (mesh.anchor, mesh.primitives.len()),
            Model::Loading(..) => return true,
            Model::Failed => return false,
        };

        if self.instances.is_empty() {
            return false;
        }
        self.upload_instances(frame, anchor);
        self.pick_seen(frame);
        self.pose(frame.queue);

        let drape = frame
            .drape
            .map(|source| source as &dyn isard_core::draw::overlay::TilePool)
            .zip(self.drape);
        // The relief under the instances is read on the CPU: a table only for the drape
        let extent = if drape.is_some() {
            self.extent
        } else {
            (self.origin, self.origin)
        };

        self.overlay.prepare_draped(&frame.scene(), self.origin, extent, drape);
        self.write_uniforms(frame, primitives);

        false
    }

    fn encode(&self, pass: &mut FramePass<'_>, encode: &Encode) {
        self.record(pass.render(), encode, true, |draws, variant, textured, glass| {
            let pipelines = if glass { &draws.glass } else { &draws.meshes };

            Some(&pipelines[variant][usize::from(textured)])
        });
    }

    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        matches!(self.model, Model::Ready(_)) && !self.instances.is_empty()
    }

    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        // All of them: the picking gives back their index
        self.record(pass, encode, false, |draws, variant, _, _| Some(&draws.pick[variant]));
    }

    fn solid(&self) -> bool {
        true
    }

    fn encode_depth(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        // The glass casts no shadow
        self.record(pass, encode, true, |draws, variant, _, glass| {
            (!glass).then(|| &draws.depth[variant])
        });
    }

    fn encode_lights(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode, _night: f32) {
        if self.glow.is_some() {
            self.record(pass, encode, true, |draws, variant, _, _| Some(&draws.lights[variant]));
        }
    }
}

impl ModelLayer {
    /// Records its primitives at every instance (`seen`: at those the view can show, if picked for it), the opaque ones
    /// then the translucent ones (glass: their color's alpha under 1, blended over what is behind them), each with the
    /// pipeline `pipeline` gives (from the draws and their variant: without or with features, skinned; textured,
    /// translucent), none: left out
    fn record<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'_>,
        encode: &Encode,
        seen: bool,
        pipeline: impl Fn(&'a Draws, usize, bool, bool) -> Option<&'a wgpu::RenderPipeline>,
    ) {
        let (Model::Ready(mesh), Some(instances), Some((_, group))) = (&self.model, &self.buffer, &self.uniforms)
        else {
            return;
        };

        if self.instances.is_empty() {
            return;
        }

        let tiles3d = &self.pipelines.tiles3d;
        let (first, count) = self
            .seen
            .iter()
            .flatten()
            .find(|s| seen && s.view == encode.view.view_proj && s.key == self.uploaded)
            .map_or((0, self.instances.len() as u32), |s| (s.first, s.count));

        if count == 0 {
            return;
        }

        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(1, &self.overlay.group(encode.shared), &[]);
        pass.set_vertex_buffer(
            1,
            instances.slice(u64::from(first) * INSTANCE_BYTES..u64::from(first + count) * INSTANCE_BYTES),
        );

        let glass = |primitive: &GpuPrimitive| primitive.color[3] < 1.0;
        let opaque = mesh.primitives.iter().enumerate().filter(|(_, p)| !glass(p));
        let translucent = mesh.primitives.iter().enumerate().filter(|(_, p)| glass(p));

        for (k, primitive) in opaque.chain(translucent) {
            // An empty primitive (a buffer of no bytes cannot be bound) is left out, empty features are none
            if primitive.count == 0 || primitive.vertices.size() == 0 || primitive.indices.size() == 0 {
                continue;
            }

            let texture = primitive.texture.and_then(|t| mesh.textures.get(t));
            // A model with animations: its vertices moved by their skin (which holds their feature)
            let skin = primitive.skin.as_ref().filter(|s| self.rig.is_some() && s.size() > 0);
            let features = skin.or(primitive.features.as_ref().filter(|f| f.size() > 0));
            let (draws, variant) = if skin.is_some() {
                (self.pipelines.skinned(encode.clipped), 0)
            } else {
                (
                    self.pipelines.draws.get(encode.clipped),
                    usize::from(features.is_some()),
                )
            };
            let Some(pipeline) = pipeline(draws, variant, texture.is_some(), glass(primitive)) else {
                continue;
            };

            pass.set_pipeline(pipeline);
            pass.set_bind_group(2, group, &[(k * SLOT) as u32]);
            pass.set_bind_group(3, texture.map_or(&tiles3d.white, |(_, g)| g), &[]);
            pass.set_vertex_buffer(0, primitive.vertices.slice(..));
            if let Some(features) = features {
                pass.set_vertex_buffer(2, features.slice(..));
            }
            pass.set_index_buffer(primitive.indices.slice(..), primitive.index_format);
            pass.draw_indexed(0..primitive.count, 0, 0..count);
        }
    }
}

impl ModelLayer {
    /// Stops the download under way
    fn abort(&self) {
        match &self.model {
            Model::Loading(_, Some(controller)) => controller.abort(),
            Model::Loading(id, None) => {
                if let Some(loader) = &self.loader {
                    abort_in_worker(loader, *id);
                }
            }
            Model::Ready(_) | Model::Failed => {}
        }
    }
}

impl Drop for ModelLayer {
    /// Stops the download and frees the decoded images still waiting
    fn drop(&mut self) {
        self.abort();

        if let Some(arrival) = self.inbox.borrow_mut().take() {
            discard(arrival);
        }
    }
}

/// The farthest a model's vertices (`positions`, from `anchor`) reach from its foot, metres at scale 1
fn reach(anchor: DVec3, positions: impl Iterator<Item = [f32; 3]>) -> f64 {
    positions
        .map(|[x, y, z]| (anchor + DVec3::new(f64::from(x), f64::from(y), f64::from(z))).length())
        .filter(|d| d.is_finite())
        .fold(0.0, f64::max)
}

/// `reach` of a model a worker decoded: its primitives' interleaved vertices (x, y, z, u, v)
fn decoded_reach(tile: &JsValue) -> f64 {
    let Ok(anchor) = js_get(tile, "anchor").dyn_into::<js_sys::Float64Array>() else {
        return 0.0;
    };
    let anchor = DVec3::new(anchor.get_index(0), anchor.get_index(1), anchor.get_index(2));

    get_array(tile, "primitives")
        .iter()
        .filter_map(|p| js_get(&p, "vertices").dyn_into::<js_sys::Float32Array>().ok())
        .map(|vertices| {
            let vertices = vertices.to_vec();

            reach(
                anchor,
                vertices.as_chunks::<5>().0.iter().map(|&[x, y, z, ..]| [x, y, z]),
            )
        })
        .fold(0.0, f64::max)
}

/// Frees what an arrival holds outside the wasm heap (decoded images)
fn discard(arrival: Arrival) {
    match arrival {
        Arrival::Mesh(_, images) => close(images),
        Arrival::Decoded(tile) => close_decoded(&tile),
        Arrival::Failed(_) => {}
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
        let gpu = (&self.gpu.device, &self.gpu.queue, self.shared.as_ref());
        let layer = ModelLayer::new(
            gpu,
            url,
            (Instance::parse(instances), ground),
            self.loader.clone(),
            &self.redraw,
        );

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
            layer.instances = Instance::parse(instances);
            layer.ground = ground;
            layer.paths.clear();
            layer.heights = None;
            layer.version += 1;
            (self.redraw)();
        }
    }

    /// Instances of a model layer moving along paths: `indices` the instance of each path, `times` (ms) and `points`
    /// (longitude, latitude, altitude) of every path in turn, `lengths` the points of each; placed at `setModelTime`
    #[wasm_bindgen(js_name = setModelPaths)]
    pub fn set_model_paths(&mut self, id: u32, indices: &[u32], times: &[f64], points: &[f64], lengths: &[u32]) {
        if let Some(layer) = self.layer_mut::<ModelLayer>(id) {
            let headings: Vec<f64> = layer.instances.iter().map(|i| i.heading).collect();

            layer.paths = indices
                .iter()
                .zip(Path::parse(times, points, lengths))
                .map(|(&i, path)| (i as usize, path, headings.get(i as usize).copied().unwrap_or(0.0)))
                .collect();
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
