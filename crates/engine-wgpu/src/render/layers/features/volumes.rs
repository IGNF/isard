//! Volume layer: polygons between a floor and a ceiling (airspace, corridors, range rings), translucent, hidden by
//! what stands before them, picked per feature.
//!
//! Each polygon is its prism (`isard_core::mesh::volumes`): ceiling, floor and walls, its rings cut short so that a wall on
//! the relief follows it. The floor's and the ceiling's heights are the features' (`setVolumeHeights`, a table read by
//! the vertex shader), each above the ground or the sea, so that a new floor costs no new mesh. The walls and caps are
//! shaded by how they face up, and the floor's and ceiling's edges drawn along the walls in the outline's color and
//! width (the features' second color and first size).

use super::lines::buffer;
use crate::engine::Engine;
use crate::gpu::js;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::layers::features::{self, Features};
use crate::render::shared::overlay::{self, Overlay};
use crate::render::{Shared, shared::table, shared::view};
use glam::DVec2;
use isard_core::mesh::shapes::Polygons;
use isard_core::mesh::volumes::{VolumeMesh, VolumeVertex, volume_mesh};
use isard_core::style::Layout;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// The attributes of a vertex: its offset in two parts, its feature, its level
const ATTRIBUTES: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32, 3 => Float32];
const _: () = assert!(size_of::<VolumeVertex>() == 24);
/// The heights' table: per feature its floor and ceiling (metres), 1 where each is above the sea
const HEIGHTS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
/// The volume shaders, after the declaration of their heights' table
const WGSL: &str = include_str!("volumes.wgsl");
const DECLARATIONS: &str = "@group(3) @binding(0) var volume_heights: texture_2d<f32>;\n";

/// The pipelines of the volume layers, made with the first
pub struct Pipelines {
    /// Group 3: the heights' table
    layout: wgpu::BindGroupLayout,
    render: wgpu::RenderPipeline,
    pick: wgpu::RenderPipeline,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("volumes"),
            entries: &[table::layout_entry(0)],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("volumes"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}\n{DECLARATIONS}{WGSL}",
                    view::WGSL,
                    overlay::wgsl(),
                    features::wgsl(Layout::CIRCLE),
                )
                .into(),
            ),
        });
        let pipeline_layout = shared.pipeline_layout(
            device,
            "volumes",
            &[&shared.overlay_layout, &shared.features_layout, &layout],
        );
        let pipeline = |pick: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("volumes"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<VolumeVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &ATTRIBUTES,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(if pick { "fragment_pick" } else { "fragment" }),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(shared.color_target(pick))],
                }),
                // Seen from inside as from outside
                primitive: wgpu::PrimitiveState::default(),
                // Hidden by what stands before them, the relief first; translucent, they hide nothing
                depth_stencil: Some(crate::render::occluded(wgpu::StencilState::default())),
                multisample: shared.multisample(pick),
                multiview_mask: None,
                cache: None,
            })
        };

        Self {
            render: pipeline(false),
            pick: pipeline(true),
            layout,
        }
    }

    /// The pipelines of the engine's volume layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .volumes
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// A volume layer: its prisms' triangles, the features' styles and heights
pub struct VolumeLayer {
    /// Per-feature style (color, outline's width and color) and visibility
    pub features: Features,
    pipelines: Rc<Pipelines>,
    overlay: Overlay,
    heights: wgpu::Texture,
    /// Group 3: the heights' table
    group: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    origin: DVec2,
    extent: (DVec2, DVec2),
    /// Drawn this frame
    shown: bool,
}

impl VolumeLayer {
    /// The volumes of `polygons` (Mercator), each that of `feature[polygon]`, `feature_count` features
    ///
    /// # Errors
    ///
    /// When the features need a table past the GPU's largest texture
    pub fn new(engine: &Engine, polygons: &Polygons, feature: &[u32], feature_count: usize) -> Result<Self, String> {
        let (device, queue, shared) = (&engine.gpu.device, &engine.gpu.queue, &engine.shared);
        let pipelines = Pipelines::of(device, shared);
        let features = Features::new(device, queue, shared, feature_count, Layout::CIRCLE)?;
        let heights = table::texture(device, "volume heights", HEIGHTS, feature_count.max(1))?;
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("volumes"),
            layout: &pipelines.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(
                    &heights.create_view(&wgpu::TextureViewDescriptor::default()),
                ),
            }],
        });
        let mut layer = Self {
            features,
            overlay: Overlay::new(device, shared),
            pipelines,
            heights,
            group,
            vertices: buffer(device, wgpu::BufferUsages::VERTEX, &[]),
            indices: buffer(device, wgpu::BufferUsages::INDEX, &[]),
            count: 0,
            origin: DVec2::ZERO,
            extent: (DVec2::ZERO, DVec2::ZERO),
            shown: false,
        };

        layer.set_geometry(device, polygons, feature);

        Ok(layer)
    }

    /// Replaces the volumes (the styles and heights stay, by feature)
    pub fn set_geometry(&mut self, device: &wgpu::Device, polygons: &Polygons, feature: &[u32]) {
        let VolumeMesh {
            vertices,
            indices,
            origin,
            min,
            max,
        } = volume_mesh(polygons, feature);

        self.vertices = buffer(device, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&vertices));
        self.indices = buffer(device, wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&indices));
        self.count = indices.len() as u32;
        self.origin = origin;
        self.extent = (min, max);
        // The extent changed: a new page table
        self.overlay.invalidate();
    }

    /// The features' floors and ceilings: four numbers each, the floor and the ceiling (metres), 1 where each is
    /// above the sea (else above the ground)
    pub fn set_heights(&self, queue: &wgpu::Queue, heights: &[f32]) {
        table::write(queue, &self.heights, bytemuck::cast_slice(heights));
    }

    /// Records its triangles, the pipeline set
    fn record(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(1, self.overlay.group(), &[]);
        pass.set_bind_group(2, &self.features.group, &[]);
        pass.set_bind_group(3, &self.group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.count, 0, 0..1);
    }
}

/// Mercator margin round the volumes over which the relief is read: their walls stand on their edges
const DRAPE_MARGIN: f64 = 1e-6;

impl Layer for VolumeLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.shown = self.count > 0 && self.features.layer.shows(frame.camera.zoom);
        if !self.shown {
            return false;
        }

        let pad = DVec2::splat(DRAPE_MARGIN);

        self.overlay
            .prepare(frame, self.origin, (self.extent.0 - pad, self.extent.1 + pad));
        self.features.prepare(frame.queue, frame.camera.zoom, frame.pixel_ratio);

        false
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        if !self.shown {
            return;
        }

        let pass = frame.render();

        pass.set_pipeline(&self.pipelines.render);
        self.record(pass, encode);
    }

    fn pickable(&self) -> bool {
        self.shown
    }

    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if !self.shown {
            return;
        }
        pass.set_pipeline(&self.pipelines.pick);
        self.record(pass, encode);
    }
}

#[wasm_bindgen]
impl Engine {
    // Volume layer of `feature_count` features: polygons given as `addFills` takes them (Mercator [0, 1],
    // interleaved), each between its feature's floor and ceiling (`setVolumeHeights`). Throws (to JavaScript) when the
    // features need a table past the GPU's largest texture. (`//`: the `///` comments are copied into the bindings)
    /// Volume layer
    ///
    /// # Errors
    ///
    /// A table too large
    #[wasm_bindgen(js_name = addVolumes)]
    pub fn add_volumes(
        &mut self,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, JsValue> {
        let points = isard_core::view::anchor::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        let layer = VolumeLayer::new(self, &polygons, feature, feature_count).map_err(js)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// New polygons of a volume layer
    #[wasm_bindgen(js_name = setVolumes)]
    pub fn set_volumes(&mut self, id: u32, points: &[f64], ring_start: &[u32], polygon_start: &[u32], feature: &[u32]) {
        let points = isard_core::view::anchor::points(points);
        let device = self.gpu.device.clone();

        if let Some(layer) = self.layer_mut::<VolumeLayer>(id) {
            layer.set_geometry(
                &device,
                &Polygons {
                    points: &points,
                    ring_start,
                    polygon_start,
                },
                feature,
            );
        }
    }

    // Four numbers a feature: floor and ceiling (metres), then 1 where each is above the sea, 0 above the ground
    /// Floors and ceilings of a volume layer
    #[wasm_bindgen(js_name = setVolumeHeights)]
    pub fn set_volume_heights(&mut self, id: u32, heights: &[f32]) {
        let queue = self.gpu.queue.clone();

        if let Some(layer) = self.layer_mut::<VolumeLayer>(id) {
            layer.set_heights(&queue, heights);
        }
    }
}
