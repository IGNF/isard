//! Extrusion layer: polygons raised into blocks (buildings), with depth, lit by the side they face and darker towards
//! their foot (`MapLibre`'s vertical gradient), their walls' windows by day (`setFacades`). Each block takes its
//! feature's color, or its value through the layer's ramp.
//!
//! The geometry comes in batches, added and removed by key: the tiles of a tiled source (one batch per tile, the
//! application loading them), or one batch for all. Each batch has its own feature tables and anchor; the ramp and the
//! layer-wide style are shared. In relief, a wall's foot stands on the ground under it and the roof at the given height
//! over the ground at the block's centroid. A translucent layer is drawn in two passes, depth then color, so that each
//! pixel shows its nearest face only.
//!
//! The blocks of a batch are sorted by square of a grid over their centroids (`geo::mesh::shapes::chunk_blocks`), each
//! one's triangles together: only the squares in view are drawn, a batch of a whole city as a tile's.

use crate::engine::Engine;
use crate::gpu::js;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::features::lines::buffer;
use crate::render::features::{self, Features};
use crate::render::overlay::{self, DRAPE_MARGIN, Overlay};
use crate::render::{Shared, view};
use geo::mesh::pieces::{Grid, Look, Visible};
use geo::mesh::shapes::{self, Block, Polygons};
use geo::style::{LayerStyle, Layout};
use geo::view::anchor;
use glam::DVec2;
use std::collections::BTreeMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Highest block above its ground, metres, to bound the batches in view (the tallest towers are lower)
const MAX_HEIGHT: f64 = 1000.0;
/// The attributes of a block's vertex: offset, centroid, feature, level, shade, along, roof
const ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32x2, 2 => Uint32, 3 => Float32, 4 => Float32, 5 => Float32, 6 => Float32x2
];
const _: () = assert!(size_of::<Block>() == 40);

/// The layer's own uniforms, as `extrusions.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BlockUniforms {
    params: [f32; 4],
}

/// The pipelines of the extrusion layers, made with the first: solid, or translucent in two passes
pub struct Pipelines {
    /// Group 3: the layer's uniforms
    layout: wgpu::BindGroupLayout,
    /// Tested and written, the blocks hiding one another
    solid: wgpu::RenderPipeline,
    /// A translucent layer's depth, its colors not written
    depth: wgpu::RenderPipeline,
    /// Then its colors, only where the depth just drawn is
    color: wgpu::RenderPipeline,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = crate::render::uniform_layout(device, "extrusions");
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("extrusions"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}\n{}",
                    view::WGSL,
                    overlay::WGSL,
                    features::wgsl(Layout::EXTRUSION),
                    include_str!("extrusions.wgsl")
                )
                .into(),
            ),
        });
        let pipeline_layout = shared.pipeline_layout(
            device,
            "extrusions",
            &[&shared.overlay_layout, &shared.features_layout, &layout],
        );
        let pipeline = |write: bool, compare, write_mask| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("extrusions"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Block>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &ATTRIBUTES,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fragment"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: shared.format,
                        blend: Some(crate::render::BLEND),
                        write_mask,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: crate::gpu::DEPTH,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(compare),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let less_equal = wgpu::CompareFunction::LessEqual;

        Self {
            solid: pipeline(true, less_equal, wgpu::ColorWrites::ALL),
            depth: pipeline(true, less_equal, wgpu::ColorWrites::empty()),
            color: pipeline(false, wgpu::CompareFunction::Equal, wgpu::ColorWrites::ALL),
            layout,
        }
    }

    /// The pipelines of the engine's extrusion layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .extrusions
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// A batch of blocks: its feature tables, its anchor, its blocks sorted by square
struct Batch {
    features: Features,
    overlay: Overlay,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    origin: DVec2,
    min: DVec2,
    max: DVec2,
    /// The grid its blocks are sorted by, the first index of each square (and the end), how far a block reaches out
    /// of its centroid (Mercator)
    grid: Grid,
    start: Vec<u32>,
    reach: f64,
    /// The squares in view and their indices, kept from frame to frame; this frame's ranges of indices
    visible: Visible,
    ranges: Vec<(u32, u32)>,
}

/// An extrusion layer: its batches (by key) of blocks, with their own feature tables, and the ramp and style they share
pub struct ExtrusionLayer {
    batches: BTreeMap<u32, Batch>,
    /// Shared by the batches
    pub layer: LayerStyle,
    ramp: Option<(Vec<u8>, f32, f32)>,
    /// Its walls show their windows (`setFacades`)
    pub facades: bool,
    pipelines: Rc<Pipelines>,
    uniforms: wgpu::Buffer,
    /// Group 3: the uniforms
    group: wgpu::BindGroup,
    /// This frame: drawn, translucent (in two passes)
    draw: bool,
    translucent: bool,
}

impl ExtrusionLayer {
    /// An empty layer: no batch until `set_batch`
    pub fn new(engine: &Engine) -> Self {
        let (device, shared) = (&engine.gpu.device, &engine.shared);
        let pipelines = Pipelines::of(device, shared);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("extrusion layer"),
            size: size_of::<BlockUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("extrusions"),
            layout: &pipelines.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });

        Self {
            batches: BTreeMap::new(),
            layer: LayerStyle::default(),
            ramp: None,
            facades: false,
            pipelines,
            uniforms,
            group,
            draw: false,
            translucent: false,
        }
    }

    /// Adds or replaces the batch `key`: polygons and the feature of each, `feature_count` features, their `roofs`
    ///
    /// # Errors
    ///
    /// When the features need a table past the GPU's largest texture
    pub fn set_batch(
        &mut self,
        (device, queue, shared): (&wgpu::Device, &wgpu::Queue, &Shared),
        key: u32,
        (polygons, feature, feature_count): (&Polygons, &[u32], usize),
        roofs: shapes::Roofs,
    ) -> Result<(), String> {
        let (min, max) = anchor::bounds(polygons.points).unwrap_or((DVec2::ZERO, DVec2::ZERO));
        let origin = (min + max) / 2.0;
        let mut blocks = shapes::extrude_in(polygons, origin, None, roofs);
        let chunks = shapes::chunk_blocks(&mut blocks);
        let mut features = Features::new(device, queue, shared, feature_count, Layout::EXTRUSION)?;

        // Polygon numbers to features
        for v in &mut blocks.vertices {
            v.feature = feature.get(v.feature as usize).copied().unwrap_or(u32::MAX);
        }
        features.set_ramp(
            queue,
            self.ramp.as_ref().map(|(rgba, lo, hi)| (rgba.as_slice(), *lo, *hi)),
        );
        self.batches.insert(
            key,
            Batch {
                features,
                overlay: Overlay::new(device, shared),
                vertices: buffer(
                    device,
                    wgpu::BufferUsages::VERTEX,
                    bytemuck::cast_slice(&blocks.vertices),
                ),
                indices: buffer(device, wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&blocks.indices)),
                count: blocks.indices.len() as u32,
                origin,
                min,
                max,
                grid: chunks.grid,
                start: chunks.start,
                reach: chunks.reach,
                visible: Visible::default(),
                ranges: Vec::new(),
            },
        );

        Ok(())
    }

    /// The feature tables of one batch, or of all
    pub fn features(&mut self, key: Option<u32>) -> Vec<&mut Features> {
        match key {
            Some(key) => self
                .batches
                .get_mut(&key)
                .map(|b| &mut b.features)
                .into_iter()
                .collect(),
            None => self.batches.values_mut().map(|b| &mut b.features).collect(),
        }
    }

    /// Ramp of every batch, present and future
    pub fn set_ramp(&mut self, queue: &wgpu::Queue, ramp: Option<(&[u8], f32, f32)>) {
        self.ramp = ramp.map(|(rgba, lo, hi)| (rgba.to_vec(), lo, hi));
        for b in self.batches.values_mut() {
            b.features.set_ramp(queue, ramp);
        }
    }

    /// How a batch looks for its squares in view: its blocks stand on the relief, up to `MAX_HEIGHT` above it, and
    /// reach `reach` out of their centroids
    fn look(frame: &Frame, batch: &Batch) -> Look {
        let exaggeration = frame.relief.map(|(_, e)| e);
        let (low, high) = anchor::heights(frame.view, exaggeration);
        let heights = (
            low,
            high + MAX_HEIGHT * frame.view.vertical * f64::from(exaggeration.unwrap_or(1.0)),
        );

        (heights, anchor::shift(batch.origin, frame.view), batch.reach, true)
    }

    /// Draws the ranges in view of each batch with the pipeline set
    fn draw_batches(&self, pass: &mut wgpu::RenderPass<'_>) {
        for batch in self.batches.values().filter(|b| !b.ranges.is_empty()) {
            pass.set_bind_group(1, batch.overlay.group(), &[]);
            pass.set_bind_group(2, &batch.features.group, &[]);
            pass.set_vertex_buffer(0, batch.vertices.slice(..));
            pass.set_index_buffer(batch.indices.slice(..), wgpu::IndexFormat::Uint32);
            for &(first, end) in &batch.ranges {
                pass.draw_indexed(first..end, 0, 0..1);
            }
        }
    }
}

impl Layer for ExtrusionLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.draw = !self.batches.is_empty() && self.layer.shows(frame.camera.zoom);
        if !self.draw {
            return false;
        }
        for batch in self.batches.values_mut() {
            let look = Self::look(frame, batch);

            batch.ranges.clear();
            batch
                .ranges
                .extend_from_slice(batch.visible.update(&batch.grid, &batch.start, frame.view, look));
            if batch.count == 0 || batch.ranges.is_empty() {
                continue;
            }

            let pad = DVec2::splat(DRAPE_MARGIN);

            batch.features.layer = self.layer;
            batch
                .features
                .prepare(frame.queue, frame.camera.zoom, frame.pixel_ratio);
            batch
                .overlay
                .prepare(frame, batch.origin, (batch.min - pad, batch.max + pad));
        }
        // A translucent color too (a feature's, or the ramp's): the faces behind would show through
        self.translucent = self.layer.translucent() || self.batches.values().any(|b| b.features.colors_translucent());
        frame.queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&BlockUniforms {
                params: [if self.facades { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
            }),
        );

        false
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        let pass = frame.render();

        if !self.draw {
            return;
        }
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(3, &self.group, &[]);
        if self.translucent {
            // Depth first: then each pixel is colored by its nearest face only
            pass.set_pipeline(&self.pipelines.depth);
            self.draw_batches(pass);
            pass.set_pipeline(&self.pipelines.color);
        } else {
            pass.set_pipeline(&self.pipelines.solid);
        }
        self.draw_batches(pass);
    }
}

#[wasm_bindgen]
impl Engine {
    /// An empty extrusion layer: its blocks come in batches (`setExtrusionBatch`)
    ///
    /// # Errors
    ///
    /// Never in practice: the layer starts empty
    #[wasm_bindgen(js_name = addExtrusions)]
    pub fn add_extrusions(&mut self) -> Result<u32, JsValue> {
        let layer = ExtrusionLayer::new(self);

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Adds or replaces batch `key` of an extrusion layer: polygons as for `addFills`, `feature_count` features (the
    /// feature style gives each its height and base height as its two sizes, metres), each polygon's roof (`Roofs`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `feature_count` features need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = setExtrusionBatch)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_extrusion_batch(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        feature: &[u32],
        feature_count: usize,
        roofs: &[u8],
        roof_heights: &[f32],
        metres: f64,
    ) -> Result<(), JsValue> {
        let points = anchor::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        let roofs = shapes::Roofs {
            shapes: roofs,
            heights: roof_heights,
            metres,
            ..shapes::Roofs::default()
        };
        let (device, queue, shared) = (self.gpu.device.clone(), self.gpu.queue.clone(), self.shared.clone());

        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer
                .set_batch(
                    (&device, &queue, &shared),
                    key,
                    (&polygons, feature, feature_count),
                    roofs,
                )
                .map_err(js)?;
        }

        Ok(())
    }

    /// Whether the buildings of an extrusion layer, or of a vector tiles layer, show their windows on their walls
    #[wasm_bindgen(js_name = setFacades)]
    pub fn set_facades(&mut self, id: u32, on: bool) {
        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.facades = on;
        } else if let Some(layer) = self.layer_mut::<crate::render::vectors::VectorLayer>(id) {
            layer.facades = on;
        }
    }

    /// Removes batch `key` of an extrusion layer (nothing if there is none)
    #[wasm_bindgen(js_name = removeExtrusionBatch)]
    pub fn remove_extrusion_batch(&mut self, id: u32, key: u32) {
        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.batches.remove(&key);
        }
    }
}
