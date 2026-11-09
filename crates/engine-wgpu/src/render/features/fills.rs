//! Fill layer: polygons (holes included) filled per feature (color, or a value through the layer's ramp), with a layer
//! opacity: basins, veils, flood areas, a mask with a hole over the rest of the world.
//!
//! On flat ground the triangles (`geo::mesh::shapes`) are drawn as they are. Over the relief a fill must lie on the
//! ground, hills and valleys alike, at any size: it is drawn as a shadow volume. Each polygon becomes a prism from below
//! the lowest ground to above the highest; the faces of the prisms that lie behind the ground are counted in the stencil
//! (z-fail: back faces add, front faces subtract), which leaves a count on exactly the ground inside a prism; the prisms
//! are then drawn once more, coloring the counted pixels and clearing the count. The cost is a few full-screen passes
//! at worst, whatever the relief, and the edges are exact to the pixel.
//!
//! The triangles are cut along a grid fine enough for the layer (`geo::mesh::shapes::square_for`) and sorted by square,
//! their order kept within a square (triangles of different squares never overlap): only the squares in view are
//! drawn, flat or in relief. On flat ground only the top cap is built and uploaded; the prism is, from the polygons
//! the layer keeps, on its first frame in relief.

use super::lines::buffer;
use crate::engine::Engine;
use crate::gpu::js;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::features::{self, Features};
use crate::render::{Shared, view};
use geo::mesh::pieces::{self, Grid, Visible};
use geo::mesh::shapes::{self, Mesh, OwnedPolygons, Pick, Polygons, Vertex, picks_of, prism_range};
use geo::style::Layout;
use glam::DVec2;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// The attributes of a vertex: its position in two parts, its feature, its level
const ATTRIBUTES: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32, 3 => Float32];
const _: () = assert!(size_of::<Vertex>() == 24);

/// The layer's own uniforms, as `fills.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FillUniforms {
    center_hi: [f32; 2],
    center_lo: [f32; 2],
    heights: [f32; 4],
}

/// The depth and stencil of the two halves of a shadow volume: the faces of the prisms behind the ground counted in the
/// stencil (z-fail, back faces add, front faces subtract), then the counted ground colored once per pixel, the count
/// cleared on the way (a clear stencil before, `FramePass::clear_stencil`, a clear one after)
pub fn volume() -> (wgpu::DepthStencilState, wgpu::DepthStencilState) {
    let face = |compare, depth_fail_op, pass_op| wgpu::StencilFaceState {
        compare,
        fail_op: pass_op,
        depth_fail_op,
        pass_op,
    };
    let stencil = |front, back| wgpu::StencilState {
        front,
        back,
        read_mask: 0xff,
        write_mask: 0xff,
    };
    let keep = wgpu::StencilOperation::Keep;
    let zero = wgpu::StencilOperation::Zero;
    let count = wgpu::DepthStencilState {
        format: crate::gpu::DEPTH,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Less),
        stencil: stencil(
            face(
                wgpu::CompareFunction::Always,
                wgpu::StencilOperation::DecrementWrap,
                keep,
            ),
            face(
                wgpu::CompareFunction::Always,
                wgpu::StencilOperation::IncrementWrap,
                keep,
            ),
        ),
        bias: wgpu::DepthBiasState::default(),
    };
    let colored = face(wgpu::CompareFunction::NotEqual, zero, zero);
    let color = wgpu::DepthStencilState {
        stencil: stencil(colored, colored),
        ..crate::render::no_depth()
    };

    (count, color)
}

/// The pipelines of the fill layers, made with the first: flat, and the two halves of a shadow volume
pub struct Pipelines {
    /// Group 1: the layer's uniforms
    layout: wgpu::BindGroupLayout,
    /// The triangles as they are, on flat ground
    flat: wgpu::RenderPipeline,
    /// The faces of the prisms behind the ground counted in the stencil (z-fail, back faces add, front faces subtract)
    count: wgpu::RenderPipeline,
    /// The counted ground colored once per pixel, the count cleared on the way
    color: wgpu::RenderPipeline,
    /// The flat one into the features' ids the effects read (`render::PICK_FORMAT`, single sampled, not blended)
    ids: wgpu::RenderPipeline,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = crate::render::uniform_layout(device, "fills");
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fills"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}",
                    view::WGSL,
                    features::wgsl(Layout::FILL),
                    include_str!("fills.wgsl")
                )
                .into(),
            ),
        });
        let pipeline_layout = shared.pipeline_layout(device, "fills", &[&layout, &shared.features_layout]);
        let pipeline = |depth_stencil: wgpu::DepthStencilState, write_mask: wgpu::ColorWrites, ids: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("fills"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &ATTRIBUTES,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(if ids { "fragment_ids" } else { "fragment" }),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: if ids { crate::render::PICK_FORMAT } else { shared.format },
                        blend: (!ids).then_some(crate::render::BLEND),
                        write_mask,
                    })],
                }),
                // Both faces: the volume counts them apart
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(depth_stencil),
                multisample: crate::render::multisample(if ids { 1 } else { shared.samples }),
                multiview_mask: None,
                cache: None,
            })
        };
        let (count, color) = volume();

        Self {
            flat: pipeline(crate::render::no_depth(), wgpu::ColorWrites::ALL, false),
            count: pipeline(count, wgpu::ColorWrites::empty(), false),
            color: pipeline(color, wgpu::ColorWrites::ALL, false),
            ids: pipeline(crate::render::no_depth(), wgpu::ColorWrites::ALL, true),
            layout,
        }
    }

    /// The pipelines of the engine's fill layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared.fills.get_or_init(|| Rc::new(Self::new(device, shared))).clone()
    }
}

/// A fill layer: its triangles sorted by grid square (the top cap, then the prism's bottom cap and walls once in relief)
pub struct FillLayer {
    /// Per-feature style (color, values) and visibility
    pub features: Features,
    pipelines: Rc<Pipelines>,
    uniforms: wgpu::Buffer,
    /// Group 1: the uniforms
    group: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// Index count of the top cap
    all: u32,
    /// The polygons: the prism is built from them in relief, the picking will test them
    polygons: OwnedPolygons,
    picks: Vec<Pick>,
    /// The side of the squares the triangles are cut along (`shapes::square_for`)
    square: f64,
    /// The prism (the bottom cap and the walls) is uploaded with the top cap: since the first frame in relief
    prism: bool,
    /// The grid the triangles are sorted by, and the first index of each square in the top cap and in the rest (the
    /// bottom cap and the walls, empty without the prism), with the ends
    grid: Grid,
    top_start: Vec<u32>,
    rest_start: Vec<u32>,
    /// The squares in view, kept from frame to frame
    visible: Visible,
    /// What this frame draws: the ranges of the top cap and of the rest, as a volume or not
    top: Vec<(u32, u32)>,
    rest: Vec<(u32, u32)>,
    volume: bool,
}

impl FillLayer {
    /// Triangulates and uploads the polygons (Mercator 0-1) and the feature of each (index below `feature_count`); the
    /// prism waits for the first frame in relief
    ///
    /// # Errors
    ///
    /// When the features need a table past the GPU's largest texture
    pub fn new(engine: &Engine, polygons: &Polygons, feature: &[u32], feature_count: usize) -> Result<Self, String> {
        let (device, queue, shared) = (&engine.gpu.device, &engine.gpu.queue, &engine.shared);
        let pipelines = Pipelines::of(device, shared);
        let features = Features::new(device, queue, shared, feature_count, Layout::FILL)?;
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fill layer"),
            size: size_of::<FillUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fills"),
            layout: &pipelines.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let mut layer = Self {
            features,
            pipelines,
            uniforms,
            group,
            vertices: buffer(device, wgpu::BufferUsages::VERTEX, &[]),
            indices: buffer(device, wgpu::BufferUsages::INDEX, &[]),
            all: 0,
            polygons: OwnedPolygons::default(),
            picks: Vec::new(),
            square: shapes::SQUARE,
            prism: false,
            grid: Grid::over(DVec2::ZERO, DVec2::ZERO, 1.0),
            top_start: vec![0, 0],
            rest_start: vec![0, 0],
            visible: Visible::default(),
            top: Vec::new(),
            rest: Vec::new(),
            volume: false,
        };

        layer.set_geometry(device, polygons, feature);

        Ok(layer)
    }

    /// Replaces the polygons; `feature`: the feature of each polygon
    pub fn set_geometry(&mut self, device: &wgpu::Device, polygons: &Polygons, feature: &[u32]) {
        let (min, max) = geo::view::anchor::bounds(polygons.points).unwrap_or((DVec2::ZERO, DVec2::ZERO));

        self.square = shapes::square_for(min, max);
        self.polygons = OwnedPolygons::new(polygons);
        self.picks = picks_of(polygons, feature);
        self.upload(device);
    }

    /// Builds the mesh of the polygons (with the prism once the layer was drawn in relief) and uploads it
    fn upload(&mut self, device: &wgpu::Device) {
        let square = self.square;
        let mut mesh: Mesh = shapes::triangulate_with(&self.polygons.as_polygons(), square, self.prism);
        let chunks = shapes::chunk(&mut mesh, square);

        // Polygon numbers to features
        for vertex in &mut mesh.vertices {
            vertex.feature = self.picks.get(vertex.feature as usize).map_or(u32::MAX, |p| p.feature);
        }

        self.grid = chunks.grid;
        self.top_start = chunks.top;
        self.rest_start = chunks.rest;
        self.visible.invalidate();
        self.vertices = buffer(device, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&mesh.vertices));
        self.indices = buffer(device, wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&mesh.indices));
        self.all = mesh.top as u32;
    }

    /// Draws the ranges of the index buffer (first index, end) with the pipeline set
    fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        for &(first, end) in self.top.iter().chain(&self.rest) {
            pass.draw_indexed(first..end, 0, 0..1);
        }
    }
}

impl Layer for FillLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.top.clear();
        self.rest.clear();
        if self.all == 0 || !self.features.layer.shows(frame.camera.zoom) {
            return false;
        }

        let view = frame.view;

        self.volume = frame.relief.is_some();
        if self.volume && !self.prism {
            self.prism = true;
            self.upload(frame.device);
        }

        // The squares in view (the prisms of a volume reach through `prism_range`, and their faces past the far plane
        // still count: kept on it); the fills are drawn where they are, on no other copy of the world
        let exaggeration = frame.relief.map_or(1.0, |(_, e)| e.max(1.0));
        let (bottom, top) = prism_range(&view.body);
        let heights = if self.volume {
            let scale = view.vertical * f64::from(exaggeration);

            (bottom * scale, top * scale)
        } else {
            (0.0, 0.0)
        };

        self.top.extend_from_slice(self.visible.update(
            &self.grid,
            &self.top_start,
            view,
            (heights, 0.0, 0.0, !self.volume),
        ));
        if self.top.is_empty() {
            return false;
        }
        // The bottom caps and the walls too, in relief
        if self.volume {
            pieces::ranges_into(self.visible.squares(), &self.rest_start, &mut self.rest);
        }

        let ((xh, xl), (yh, yl)) = (
            geo::view::anchor::split(frame.camera.center.x),
            geo::view::anchor::split(frame.camera.center.y),
        );

        self.features.prepare(frame.queue, frame.camera.zoom, frame.pixel_ratio);
        frame.queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&FillUniforms {
                center_hi: [xh, yh],
                center_lo: [xl, yl],
                heights: [
                    bottom as f32 * exaggeration,
                    top as f32 * exaggeration,
                    if self.volume { 1.0 } else { 0.0 },
                    0.0,
                ],
            }),
        );

        false
    }

    fn pick_ground(&self, m: DVec2, zoom: f64) -> Option<u32> {
        if !self.features.layer.shows(zoom) {
            return None;
        }

        // The last polygon drawn is on top
        let polygons = self.polygons.as_polygons();

        self.picks
            .iter()
            .rev()
            .find(|p| p.holds(&polygons, m))
            .map(|p| p.feature)
    }

    fn has_ids(&self) -> bool {
        true
    }

    /// On flat ground only: over the relief, the shadow volume colors a pixel from whichever prism's face it meets
    /// first, a neighbour's at times; its ids would be as wrong
    fn encode_ids(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if self.top.is_empty() || self.volume {
            return;
        }

        let flat = &self.pipelines.ids;

        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(1, &self.group, &[]);
        pass.set_bind_group(2, &self.features.group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_pipeline(flat);
        self.draw(pass);
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        if self.top.is_empty() {
            return;
        }
        // A shadow volume counts from a clear stencil, and leaves it clear
        if self.volume {
            frame.clear_stencil();
        }

        let pass = frame.render();

        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(1, &self.group, &[]);
        pass.set_bind_group(2, &self.features.group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        if self.volume {
            pass.set_stencil_reference(0);
            pass.set_pipeline(&self.pipelines.count);
            self.draw(pass);
            pass.set_pipeline(&self.pipelines.color);
            self.draw(pass);
        } else {
            pass.set_pipeline(&self.pipelines.flat);
            self.draw(pass);
        }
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
    ) -> Result<u32, JsValue> {
        let points = geo::view::anchor::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        let layer = FillLayer::new(self, &polygons, feature, feature_count).map_err(js)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// New polygons for a fill layer (same arguments as `addFills`, the same features)
    #[wasm_bindgen(js_name = setFills)]
    pub fn set_fills(&mut self, id: u32, points: &[f64], ring_start: &[u32], polygon_start: &[u32], feature: &[u32]) {
        let points = geo::view::anchor::points(points);
        let device = self.gpu.device.clone();

        if let Some(layer) = self.layer_mut::<FillLayer>(id) {
            let polygons = Polygons {
                points: &points,
                ring_start,
                polygon_start,
            };

            layer.set_geometry(&device, &polygons, feature);
        }
    }
}
