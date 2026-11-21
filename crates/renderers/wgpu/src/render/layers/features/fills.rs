//! The fill layer on wgpu: its page API and its part of the frame. The layer itself, without a GPU, is the scene's
//! (`isard_scene::data::fills`), drawn from its list by `render::draw` (`Material::Fills`, its pipelines made from its
//! description: `Pipelines`); over the relief, each pixel's feature drawn here before the frame's pass when the layer
//! wants it (`offscreen`: into an image of the canvas's size the scene's draws then read).

use crate::engine::Engine;
use crate::layer::{Encode, Frame, Layer, PassTimes};
use crate::render::Shared;
use crate::render::draw::groups;
use crate::render::draw::steps::Steps;
use crate::render::shaders::{self, Shader};
use crate::render::shared::table;
use glam::DVec2;
use isard_core::draw::gpu::Image;
use isard_core::draw::{DrawList, Material, Pass};
use isard_core::mesh::shapes::Polygons;
pub use isard_scene::data::fills::FillLayer as SceneFills;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Each pixel's feature over the relief: its number + 1, 0 for none
const PIXEL_FEATURES: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// The fill layers' materials: flat, and over the relief a shadow volume, with each pixel's feature or not
const MATERIALS: [Material; 3] = [
    Material::Fills {
        volume: false,
        varied: false,
    },
    Material::Fills {
        volume: true,
        varied: false,
    },
    Material::Fills {
        volume: true,
        varied: true,
    },
];

/// The pipelines of the fill layers, made with the first
pub struct Pipelines {
    /// Group 1: the layer's uniforms, the relief's ground, each pixel's feature, its tables
    layout: wgpu::BindGroupLayout,
    pub(crate) steps: Steps,
    /// Each pixel's feature over the relief (`PIXEL_FEATURES`), over the screen: the last triangle of its square holding
    /// its ground point
    feature: wgpu::RenderPipeline,
    /// Group 1's images while none is drawn
    no_ground: wgpu::TextureView,
    no_features: wgpu::TextureView,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = group_layout(device);
        let pipeline_layout = |label| shared.pipeline_layout(device, label, &[&layout, &shared.features_layout]);
        let module = shaders::module(device, &Shader::Fills);

        Self {
            steps: Steps::new(device, shared, pipeline_layout("fills"), ("fills", &MATERIALS)),
            feature: screen_pipeline(device, &module, &pipeline_layout("fills, pixel features")),
            no_ground: blank(device, "fills, no ground", wgpu::TextureFormat::Rgba8Unorm),
            no_features: blank(device, "fills, no features", PIXEL_FEATURES),
            layout,
        }
    }

    /// The pipelines of the engine's fill layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .materials
            .fills
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }

    /// Group 1's layout and its stand-ins: the relief's ground, each pixel's feature
    pub(crate) fn group(&self) -> (&wgpu::BindGroupLayout, (&wgpu::TextureView, &wgpu::TextureView)) {
        (&self.layout, (&self.no_ground, &self.no_features))
    }
}

/// The pipeline of each pixel's feature over the relief: a triangle over the screen, no depth
fn screen_pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("fills, pixel features"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex_screen"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fragment_pixel_feature"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(PIXEL_FEATURES.into())],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: crate::render::multisample(1),
        multiview_mask: None,
        cache: None,
    })
}

/// The layout of a fill layer's group (1): its uniforms, the relief's ground, the pixels' features, its squares'
/// heights, its triangles and each square's range of them
fn group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fills"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: crate::render::UNIFORM_STAGES,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            texture(1, wgpu::TextureSampleType::Float { filterable: false }),
            texture(2, wgpu::TextureSampleType::Uint),
            table::layout_entry(3),
            texture(4, wgpu::TextureSampleType::Uint),
            texture(5, wgpu::TextureSampleType::Uint),
        ],
    })
}

/// A texture of one pixel, nothing in it: a group's stand-in
fn blank(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// Each pixel's feature over the relief (`PIXEL_FEATURES`), at the canvas's size, kept by the GPU's memory as the
/// scene's draws bind it
struct PixelFeatures {
    size: (u32, u32),
    view: wgpu::TextureView,
    image: Image,
}

impl PixelFeatures {
    fn new(frame: &Frame) -> Self {
        let view = frame
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("fills, pixel features"),
                size: wgpu::Extent3d {
                    width: frame.canvas.0.max(1),
                    height: frame.canvas.1.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: PIXEL_FEATURES,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        Self {
            size: frame.canvas,
            image: frame.shared.memory.keep_view(view.clone()),
            view,
        }
    }
}

/// The scene's fill layer (which it derefs to) and, over the relief, the image of each pixel's feature
pub struct FillLayer {
    scene: SceneFills,
    pipelines: Rc<Pipelines>,
    pixel_features: Option<PixelFeatures>,
}

impl std::ops::Deref for FillLayer {
    type Target = SceneFills;

    fn deref(&self) -> &SceneFills {
        &self.scene
    }
}

impl std::ops::DerefMut for FillLayer {
    fn deref_mut(&mut self) -> &mut SceneFills {
        &mut self.scene
    }
}

impl isard_engine::layer::LayerState for FillLayer {
    fn wants_ground_depth(&self, zoom: f64) -> bool {
        self.scene.wants_ground_depth(zoom)
    }

    fn pick_ground(&self, m: DVec2, zoom: f64) -> Option<u32> {
        self.scene.pick(m, zoom)
    }

    fn has_ids(&self) -> bool {
        true
    }
}

impl Layer for FillLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        let scene_frame = frame.scene();

        // Each pixel's feature, at the canvas's size, while the layer wants it
        if self.scene.wants_pixel_features(&scene_frame) {
            if self.pixel_features.as_ref().is_none_or(|p| p.size != frame.canvas) {
                self.pixel_features = Some(PixelFeatures::new(frame));
            }
        } else {
            self.pixel_features = None;
        }
        self.scene
            .set_pixel_features(self.pixel_features.as_ref().map(|p| p.image.object()));

        self.scene.prepare(&scene_frame)
    }

    fn draws(&self) -> Option<(&DrawList, &dyn crate::render::draw::Resources)> {
        Some((self.scene.list(), &self.scene))
    }

    fn offscreen(&self, encoder: &mut wgpu::CommandEncoder, encode: &Encode, times: &mut PassTimes<'_, '_>) {
        let Some(target) = self
            .pixel_features
            .as_ref()
            .filter(|_| !self.scene.list().draws().is_empty())
        else {
            return;
        };
        // Not the layer's group: a pass takes in every group bound, and that one reads the image written here
        let Some(group) = groups::fills(encode.shared, &self.scene.pixel_group()) else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fills, pixel features"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            timestamp_writes: times.render(),
            ..Default::default()
        });

        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(1, &group, &[]);
        pass.set_bind_group(
            2,
            &groups::features(encode.shared, &self.scene.features.bindings()),
            &[],
        );
        pass.set_pipeline(&self.pipelines.feature);
        pass.draw(0..3, 0..1);
    }

    /// Flat, or over the relief each pixel's feature: a shadow volume from the clear stencil the picking pass starts
    /// with, left clear
    fn encode_ids(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        pass.set_stencil_reference(0);
        crate::render::draw::encode(pass, (self.scene.list(), &self.scene), Pass::Pick, encode);
    }
}

#[wasm_bindgen]
impl Engine {
    /// Fill layer of `feature_count` features: polygons given by their points (Mercator [0, 1], interleaved), the first
    /// point of each ring (`ring_start`, one more entry than rings), the first ring of each polygon (`polygon_start`,
    /// one more entry than polygons; the first ring is the outer one, the others holes) and the feature of each polygon
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `feature_count` features need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = addFills)]
    pub fn add_fills(
        &mut self,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, crate::host::Error> {
        let points = isard_core::view::anchor::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        // The fills' pipelines made with the first layer drawing them
        let pipelines = Pipelines::of(&self.gpu.device, &self.shared);
        let scene = SceneFills::new(&self.shared.memory, &polygons, feature, feature_count)?;
        let layer = FillLayer {
            scene,
            pipelines,
            pixel_features: None,
        };

        Ok(self.add_layer(Box::new(layer)))
    }

    /// New polygons for a fill layer (same arguments as `addFills`, the same features)
    #[wasm_bindgen(js_name = setFills)]
    pub fn set_fills(&mut self, id: u32, points: &[f64], ring_start: &[u32], polygon_start: &[u32], feature: &[u32]) {
        let points = isard_core::view::anchor::points(points);
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<FillLayer>(id) {
            let polygons = Polygons {
                points: &points,
                ring_start,
                polygon_start,
            };

            layer.set_geometry(&shared.memory, &polygons, feature);
        }
    }
}
