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
//!
//! Linked to a network layer (`linkExtrusionNetwork`), each block takes the travel time to it from the network's node
//! values (two nodes and the cost from each, per block: `setExtrusionAnchors`), so that the buildings recolor with the
//! network in the same frame, at no cost.
//!
//! A raster layer draped on it (`setDrape`) colors its roofs, or every face: each batch reads the raster's tiles
//! through its overlay (`Overlay::prepare_draped`).

use crate::engine::Engine;
use crate::gpu::js;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::draped::DrapeStyle;
use crate::render::features::lines::buffer;
use crate::render::features::{self, Features};
use crate::render::network::NetworkLayer;
use crate::render::overlay::{self, DRAPE_MARGIN, Overlay};
use crate::render::{Clippable, Shared, table, view};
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

/// The value a block is colored by (`extrusions.wgsl`'s `block_value`): with a linked network (`blocks.params.y`), the
/// quickest way from its two nodes (their values, plus the costs from them: the batch's anchors), none past the highest
/// value shown; else its own
const LINKED: &str = "
@group(3) @binding(1) var network_values: texture_2d<f32>;
@group(3) @binding(2) var block_anchors: texture_2d<f32>;

fn node_value(i: f32) -> f32 {
  let t = textureLoad(network_values, table_texel(u32(i)), 0).r;
  return select(1e30, t, t >= 0.0 && t < 1e29);
}

fn block_landmark(f: u32) -> f32 {
  return 0.0;
}

fn block_pattern_texel(texel: vec2<i32>) -> vec4<f32> {
  return vec4<f32>(0.0);
}

fn block_value(f: u32, own: f32) -> f32 {
  if (blocks.params.y < 0.5) {
    return own;
  }
  let a = textureLoad(block_anchors, table_texel(f), 0);
  let v = min(node_value(a.x) + a.z, node_value(a.y) + a.w);
  return select(v, 1e30, v > blocks.params.z);
}
";

/// A batch's own uniforms, as `extrusions.wgsl` reads them (the vector tiles' blocks' too)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BlockUniforms {
    pub params: [f32; 4],
    /// The patterns' origin, the zoom and the atlas's size (the vector tiles' blocks; none here)
    pub pattern: [f32; 4],
    pub zoom: [f32; 4],
}

/// The pipelines of the extrusion layers, made with the first: solid, or translucent in two passes
pub struct Pipelines {
    /// Group 3: a batch's uniforms, the linked network's values, the batch's anchors on it
    layout: wgpu::BindGroupLayout,
    draws: Clippable<Draws>,
}

/// The pipelines of the extrusions' draws
struct Draws {
    /// Tested and written, the blocks hiding one another
    solid: wgpu::RenderPipeline,
    /// A translucent layer's depth, its colors not written
    depth: wgpu::RenderPipeline,
    /// Then its colors, only where the depth just drawn is
    color: wgpu::RenderPipeline,
    /// The picking pass's
    pick: wgpu::RenderPipeline,
    /// Their depth alone, into a scene's depth (the sun's map, the camera's)
    depth_only: wgpu::RenderPipeline,
    /// The lit windows at night, added on the faces drawn
    lights: wgpu::RenderPipeline,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("extrusions"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                table::layout_entry(1),
                table::layout_entry(2),
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("extrusions"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}\n{LINKED}{}",
                    view::WGSL,
                    overlay::wgsl(),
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
        let for_draws = device.clone();
        let targets = [false, true].map(|pick| (shared.color_target(pick), shared.multisample(pick)));
        let format = shared.format;
        let draws = Clippable::new(move |clipped| {
            Draws::new(&for_draws, (&module, &pipeline_layout), (&targets, format), clipped)
        });

        Self { layout, draws }
    }

    /// The pipelines of the engine's extrusion layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .extrusions
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

impl Draws {
    /// The draws' pipelines, `clipped` cut by the clipping volume; `targets` the frame's and the picking pass's (color,
    /// multisampling), `format` the frame's
    fn new(
        device: &wgpu::Device,
        (module, pipeline_layout): (&wgpu::ShaderModule, &wgpu::PipelineLayout),
        (targets, format): (
            &[(wgpu::ColorTargetState, wgpu::MultisampleState); 2],
            wgpu::TextureFormat,
        ),
        clipped: bool,
    ) -> Self {
        // `pick`: into the picking pass, its depth tested and written, else the frame
        let pipeline = |write: bool, compare, write_mask, pick: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("extrusions"),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vertex"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Block>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &ATTRIBUTES,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(if pick { "fragment_pick" } else { "fragment" }),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[crate::render::clip_constant(clipped)],
                        ..Default::default()
                    },
                    targets: &[Some(wgpu::ColorTargetState {
                        write_mask,
                        ..targets[usize::from(pick)].0.clone()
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
                multisample: targets[usize::from(pick)].1,
                multiview_mask: None,
                cache: None,
            })
        };
        let less_equal = wgpu::CompareFunction::LessEqual;

        let depth_only = crate::render::depth_pipeline(
            device,
            pipeline_layout,
            (module, "vertex", "fragment_clip_depth", clipped),
            &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Block>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &ATTRIBUTES,
            })],
            wgpu::PrimitiveState::default(),
            wgpu::StencilState::default(),
        );

        let lights = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("extrusion lights"),
            layout: Some(pipeline_layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Block>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &ATTRIBUTES,
                })],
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
        });

        Self {
            depth_only,
            lights,
            solid: pipeline(true, less_equal, wgpu::ColorWrites::ALL, false),
            pick: pipeline(true, less_equal, wgpu::ColorWrites::ALL, true),
            depth: pipeline(true, less_equal, wgpu::ColorWrites::empty(), false),
            color: pipeline(false, wgpu::CompareFunction::Equal, wgpu::ColorWrites::ALL, false),
        }
    }
}

/// A batch of blocks: its feature tables, its anchor, its blocks sorted by square
struct Batch {
    features: Features,
    overlay: Overlay,
    /// Its uniforms and its group (3, with the link's generation it binds), its anchors on the linked network (RGBA32F
    /// per feature: node A, node B, the costs from them)
    uniforms: wgpu::Buffer,
    group: Option<(u64, wgpu::BindGroup)>,
    anchors: Option<wgpu::Texture>,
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
    /// A raster layer draped on its roofs, or every face (`setDrape`)
    pub drape: Option<DrapeStyle>,
    pipelines: Rc<Pipelines>,
    /// The network whose node values color the blocks: its id, its values, the highest value shown; the generation of
    /// the link (the batches' groups made again when it changes)
    link: Option<(u32, wgpu::Texture, f32)>,
    generation: u64,
    /// Bound without a link, or without anchors
    empty: (wgpu::Texture, wgpu::Texture),
    /// This frame: drawn, translucent (in two passes)
    draw: bool,
    translucent: bool,
}

impl ExtrusionLayer {
    /// An empty layer: no batch until `set_batch`
    pub fn new(engine: &Engine) -> Self {
        let (device, shared) = (&engine.gpu.device, &engine.shared);
        let empty = |format| table::texture(device, "no network", format, 1);
        let (Ok(values), Ok(anchors)) = (
            empty(wgpu::TextureFormat::R32Float),
            empty(wgpu::TextureFormat::Rgba32Float),
        ) else {
            unreachable!("a table of one entry fits any GPU");
        };

        Self {
            batches: BTreeMap::new(),
            layer: LayerStyle::default(),
            ramp: None,
            facades: false,
            drape: None,
            pipelines: Pipelines::of(device, shared),
            link: None,
            generation: 0,
            empty: (values, anchors),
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
                uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("extrusion batch"),
                    size: size_of::<BlockUniforms>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                group: None,
                anchors: None,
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

    /// Colors the blocks by the node values of a network (its id, its values, the highest value shown), or by their
    /// own (None)
    pub fn link(&mut self, link: Option<(u32, wgpu::Texture, f32)>) {
        self.link = link;
        self.generation += 1;
    }

    /// Per feature of batch `key`: the two network nodes and the costs from them (4 floats per feature)
    ///
    /// # Errors
    ///
    /// When the batch's features need a table past the GPU's largest texture
    pub fn set_anchors(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: u32,
        anchors: &[f32],
    ) -> Result<(), String> {
        let Some(batch) = self.batches.get_mut(&key) else {
            return Ok(());
        };
        let n = batch.features.count;
        let mut padded = vec![0f32; n * 4];
        let given = anchors.len().min(n * 4);

        padded[..given].copy_from_slice(&anchors[..given]);
        if batch.anchors.is_none() {
            batch.anchors = Some(table::texture(
                device,
                "extrusion anchors",
                wgpu::TextureFormat::Rgba32Float,
                n,
            )?);
            batch.group = None;
        }
        if let Some(texture) = &batch.anchors {
            table::write(queue, texture, bytemuck::cast_slice(&padded));
        }

        Ok(())
    }

    /// A batch's group (3): its uniforms, the linked network's values and its anchors, else the empty tables
    fn group(&self, device: &wgpu::Device, batch: &Batch) -> wgpu::BindGroup {
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let values = view(self.link.as_ref().map_or(&self.empty.0, |(_, values, _)| values));
        let anchors = view(batch.anchors.as_ref().unwrap_or(&self.empty.1));

        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("extrusions"),
            layout: &self.pipelines.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: batch.uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&values),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&anchors),
                },
            ],
        })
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
            let Some((_, group)) = &batch.group else {
                continue;
            };

            pass.set_bind_group(1, batch.overlay.group(), &[]);
            pass.set_bind_group(2, &batch.features.group, &[]);
            pass.set_bind_group(3, group, &[]);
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
        let mut batches = std::mem::take(&mut self.batches);
        let drape = frame.drape.zip(self.drape);

        // The picking pass numbers the layer's features in turn, batch after batch (out of view or not)
        let mut base = 0u32;

        for batch in batches.values_mut() {
            let first = base;

            base = base.wrapping_add(batch.features.count as u32);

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
            batch.overlay.pick_base = first;
            batch
                .overlay
                .prepare_draped(frame, batch.origin, (batch.min - pad, batch.max + pad), drape);

            let linked = self.link.as_ref().filter(|_| batch.anchors.is_some());

            frame.queue.write_buffer(
                &batch.uniforms,
                0,
                bytemuck::bytes_of(&BlockUniforms {
                    params: [
                        if self.facades { 1.0 } else { 0.0 },
                        if linked.is_some() { 1.0 } else { 0.0 },
                        linked.map_or(0.0, |(_, _, max)| *max),
                        frame.night,
                    ],
                    ..bytemuck::Zeroable::zeroed()
                }),
            );
            if batch.group.as_ref().is_none_or(|(g, _)| *g != self.generation) {
                batch.group = Some((self.generation, self.group(frame.device, batch)));
            }
        }
        self.batches = batches;
        // A translucent color too (a feature's, or the ramp's): the faces behind would show through
        self.translucent = self.layer.translucent() || self.batches.values().any(|b| b.features.colors_translucent());

        false
    }

    fn forget(&mut self, id: u32) {
        if self.link.as_ref().is_some_and(|(network, _, _)| *network == id) {
            self.link(None);
        }
    }

    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        let pass = frame.render();

        if !self.draw {
            return;
        }
        let draws = self.pipelines.draws.get(encode.clipped);

        pass.set_bind_group(0, encode.view_group, &[]);
        if self.translucent {
            // Depth first: then each pixel is colored by its nearest face only
            pass.set_pipeline(&draws.depth);
            self.draw_batches(pass);
            pass.set_pipeline(&draws.color);
        } else {
            pass.set_pipeline(&draws.solid);
        }
        self.draw_batches(pass);
    }

    fn pickable(&self) -> bool {
        self.draw
    }

    fn solid(&self) -> bool {
        true
    }

    fn encode_depth(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if !self.draw {
            return;
        }
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_pipeline(&self.pipelines.draws.get(encode.clipped).depth_only);
        self.draw_batches(pass);
    }

    fn encode_lights(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode, _night: f32) {
        if !self.draw {
            return;
        }
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_pipeline(&self.pipelines.draws.get(encode.clipped).lights);
        self.draw_batches(pass);
    }

    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if !self.draw {
            return;
        }
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_pipeline(&self.pipelines.draws.get(encode.clipped).pick);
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

    /// Colors an extrusion layer by the node values of network layer `network` (undefined: by its own values): each
    /// block takes min(value(A) + cost from A, value(B) + cost from B) from its anchors (`setExtrusionAnchors`),
    /// through the layer's ramp, up to `max` (above: its own color)
    #[wasm_bindgen(js_name = linkExtrusionNetwork)]
    pub fn link_extrusion_network(&mut self, id: u32, network: Option<u32>, max: f32) {
        let values = network.and_then(|n| {
            self.layer::<NetworkLayer>(n)
                .map(|l| (n, l.values_texture().clone(), max))
        });

        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.link(values);
        }
    }

    /// Anchors of batch `key` on the linked network: per feature, node A, node B, cost from A, cost from B
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the batch's features need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = setExtrusionAnchors)]
    pub fn set_extrusion_anchors(&mut self, id: u32, key: u32, anchors: &[f32]) -> Result<(), JsValue> {
        let (device, queue) = (self.gpu.device.clone(), self.gpu.queue.clone());

        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.set_anchors(&device, &queue, key, anchors).map_err(js)?;
        }

        Ok(())
    }

    /// Removes batch `key` of an extrusion layer (nothing if there is none)
    #[wasm_bindgen(js_name = removeExtrusionBatch)]
    pub fn remove_extrusion_batch(&mut self, id: u32, key: u32) {
        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.batches.remove(&key);
        }
    }
}
