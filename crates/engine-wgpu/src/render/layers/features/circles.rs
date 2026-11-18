//! Circle layer: points drawn as discs with a stroke, styled per feature (fill and stroke colors, radius and stroke
//! width as zoom stops, a value through the layer's ramp): gauges, stations, marks. Each point is an instanced quad,
//! the disc worked out per pixel (`circles.wgsl`). Facing the screen (`MapLibre`'s `circle-pitch-alignment:
//! viewport`) or lying on the ground (`map`); in relief, standing on the ground, the hills hiding them; on the globe,
//! hidden past its horizon.
//!
//! The points are sorted by square of a grid over the layer (`isard_core::mesh::points`), in their order within a square:
//! only the squares in view are drawn. Circles of different squares overlapping may stack in another order than the
//! points'.

use super::lines::buffer;
use crate::engine::Engine;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::layers::features::{self, Features};
use crate::render::shared::overlay::{self, DRAPE_MARGIN, Overlay};
use crate::render::{Shared, shared::view};
use glam::DVec2;
use isard_core::mesh::pieces::{Grid, Visible};
use isard_core::mesh::points::{Point, sort};
use isard_core::style::Layout;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Margin around the points when culling the layer, CSS pixels: the circles reach that far out of their centers
const CULL_MARGIN: f64 = 128.0;
/// Bytes per point: offset in two parts, feature
const STRIDE: u64 = size_of::<Point>() as u64;
/// The attributes of a point: offset, feature, the offset's low part
const ATTRIBUTES: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![0 => Float32x2, 2 => Float32x2, 1 => Uint32];
const _: () = assert!(STRIDE == 20);

/// The layer's own uniforms, as `circles.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CircleUniforms {
    params: [f32; 4],
}

/// The pipeline of the circle layers, made with the first
pub struct Pipelines {
    /// Group 3: the layer's uniforms
    layout: wgpu::BindGroupLayout,
    render: wgpu::RenderPipeline,
    /// The picking pass's
    pick: wgpu::RenderPipeline,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = crate::render::uniform_layout(device, "circles");
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("circles"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}\n{}",
                    view::WGSL,
                    overlay::wgsl(),
                    features::wgsl(Layout::CIRCLE),
                    include_str!("circles.wgsl")
                )
                .into(),
            ),
        });
        let pipeline_layout = shared.pipeline_layout(
            device,
            "circles",
            &[&shared.overlay_layout, &shared.features_layout, &layout],
        );
        // `pick`: into the picking pass, else the frame
        let pipeline = |pick: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("circles"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: STRIDE,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &ATTRIBUTES,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(if pick { "fragment_pick" } else { "fragment" }),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(shared.color_target(pick))],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                // Hidden by the hills, in relief
                depth_stencil: Some(crate::render::occluded(wgpu::StencilState::default())),
                multisample: shared.multisample(pick),
                multiview_mask: None,
                cache: None,
            })
        };

        Self {
            layout,
            render: pipeline(false),
            pick: pipeline(true),
        }
    }

    /// The pipeline of the engine's circle layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .circles
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// A circle layer: its points sorted by grid square, one instanced quad each
pub struct CircleLayer {
    /// Per-feature style (colors, radius and stroke width stops, values) and visibility
    pub features: Features,
    /// Lying on the ground rather than facing the screen
    pub on_ground: bool,
    pipelines: Rc<Pipelines>,
    overlay: Overlay,
    uniforms: wgpu::Buffer,
    /// Group 3: the uniforms
    group: wgpu::BindGroup,
    points: wgpu::Buffer,
    origin: DVec2,
    min: DVec2,
    max: DVec2,
    /// The culling grid and the first point of each of its squares (and the end)
    grid: Grid,
    start: Vec<u32>,
    count: usize,
    /// The squares in view and their points, kept from frame to frame
    visible: Visible,
    /// The ranges of points this frame draws
    ranges: Vec<(u32, u32)>,
}

impl CircleLayer {
    /// Uploads the points (x, y pairs in Mercator 0-1) and the feature of each (index below `feature_count`), sorted by
    /// square of the culling grid
    ///
    /// # Errors
    ///
    /// When the features need a table past the GPU's largest texture
    pub fn new(engine: &Engine, points: &[f64], feature: &[u32], feature_count: usize) -> Result<Self, String> {
        let (device, queue, shared) = (&engine.gpu.device, &engine.gpu.queue, &engine.shared);
        let pipelines = Pipelines::of(device, shared);
        let features = Features::new(device, queue, shared, feature_count, Layout::CIRCLE)?;
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("circle layer"),
            size: size_of::<CircleUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("circles"),
            layout: &pipelines.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let mut layer = Self {
            features,
            on_ground: false,
            pipelines,
            overlay: Overlay::new(device, shared),
            uniforms,
            group,
            points: buffer(device, wgpu::BufferUsages::VERTEX, &[]),
            origin: DVec2::ZERO,
            min: DVec2::ZERO,
            max: DVec2::ZERO,
            grid: Grid::over(DVec2::ZERO, DVec2::ZERO, 1.0),
            start: vec![0, 0],
            count: 0,
            visible: Visible::default(),
            ranges: Vec::new(),
        };

        layer.set_geometry(device, points, feature);

        Ok(layer)
    }

    /// Replaces the points (Mercator, interleaved) and their features
    pub fn set_geometry(&mut self, device: &wgpu::Device, points: &[f64], feature: &[u32]) {
        let sorted = sort(points, feature);

        self.origin = sorted.origin();
        self.points = buffer(device, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&sorted.data));
        self.count = sorted.data.len();
        (self.min, self.max, self.grid, self.start) = (sorted.min, sorted.max, sorted.grid, sorted.start);
        self.visible.invalidate();
        // The extent changed: a new page table
        self.overlay.invalidate();
    }
}

impl Layer for CircleLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.ranges.clear();
        if self.count == 0 || !self.features.layer.shows(frame.camera.zoom) {
            return false;
        }

        // The circles reach `CULL_MARGIN` out of their points
        let look = overlay::look(
            self.origin,
            frame.view,
            frame.relief.map(|(_, e)| e),
            CULL_MARGIN / frame.view.world_size,
        );

        self.ranges
            .extend_from_slice(self.visible.update(&self.grid, &self.start, frame.view, look));
        if self.ranges.is_empty() {
            return false;
        }

        let pad = DVec2::splat(DRAPE_MARGIN);

        self.overlay
            .prepare(frame, self.origin, (self.min - pad, self.max + pad));
        self.features.prepare(frame.queue, frame.camera.zoom, frame.pixel_ratio);
        frame.queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&CircleUniforms {
                params: [if self.on_ground { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
            }),
        );

        false
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        if self.ranges.is_empty() {
            return;
        }

        let pass = frame.render();

        pass.set_pipeline(&self.pipelines.render);
        self.record(pass, encode);
    }

    fn pickable(&self) -> bool {
        !self.ranges.is_empty()
    }

    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if self.ranges.is_empty() {
            return;
        }

        pass.set_pipeline(&self.pipelines.pick);
        self.record(pass, encode);
    }
}

impl CircleLayer {
    /// Records the draws of its points in view, the pipeline set
    fn record(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(1, self.overlay.group(), &[]);
        pass.set_bind_group(2, &self.features.group, &[]);
        pass.set_bind_group(3, &self.group, &[]);
        // Each range from its own first point (no first instance on WebGL2)
        for &(first, end) in &self.ranges {
            pass.set_vertex_buffer(0, self.points.slice(u64::from(first) * STRIDE..u64::from(end) * STRIDE));
            pass.draw(0..4, 0..end - first);
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// Circle layer of `feature_count` features: points (Mercator [0, 1], interleaved) and the feature of each
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `feature_count` features need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = addCircles)]
    pub fn add_circles(
        &mut self,
        points: &[f64],
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, crate::host::Error> {
        let layer = CircleLayer::new(self, points, feature, feature_count)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// New points for a circle layer (same features)
    #[wasm_bindgen(js_name = setCircles)]
    pub fn set_circles(&mut self, id: u32, points: &[f64], feature: &[u32]) {
        let device = self.gpu.device.clone();

        if let Some(layer) = self.layer_mut::<CircleLayer>(id) {
            layer.set_geometry(&device, points, feature);
        }
    }

    /// Circles lying on the ground (true) or facing the screen
    #[wasm_bindgen(js_name = setCircleAlignment)]
    pub fn set_circle_alignment(&mut self, id: u32, on_ground: bool) {
        if let Some(layer) = self.layer_mut::<CircleLayer>(id) {
            layer.on_ground = on_ground;
        }
    }
}
