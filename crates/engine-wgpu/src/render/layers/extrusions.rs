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
//! The blocks of a batch are sorted by square of a grid over their centroids (`isard_core::city::extrusion::chunk_blocks`), each
//! one's triangles together: only the squares in view are drawn, a batch of a whole city as a tile's.
//!
//! Linked to a network layer (`linkExtrusionNetwork`), each block takes the travel time to it from the network's node
//! values (two nodes and the cost from each, per block: `setExtrusionAnchors`), so that the buildings recolor with the
//! network in the same frame, at no cost.
//!
//! A raster layer draped on it (`setDrape`) colors its roofs, or every face: each batch reads the raster's tiles
//! through its overlay (`Overlay::prepare_draped`).

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::draw::{Groups, Resources, Store, blocks};
use crate::render::layers::features::Features;
use crate::render::layers::features::lines::buffer;
use crate::render::layers::network::NetworkLayer;
use crate::render::shared::draped::DrapeStyle;
use crate::render::shared::overlay::{DRAPE_MARGIN, Overlay};
use crate::render::{Shared, shared::table};
use glam::DVec2;
use isard_core::city::extrusion;
use isard_core::draw::{Blocks, Draw, DrawList, Handle, Material, Pass, Passes};
use isard_core::mesh::pieces::{Grid, Look, Visible};
use isard_core::mesh::shapes::Polygons;
use isard_core::style::{LayerStyle, Layout};
use isard_core::view::anchor;
use std::collections::BTreeMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Highest block above its ground, metres, to bound the batches in view (the tallest towers are lower)
const MAX_HEIGHT: f64 = 1000.0;

/// The value a block is colored by (`extrusions.wgsl`'s `block_value`): with a linked network (`blocks.params.y`), the
/// quickest way from its two nodes (their values, plus the costs from them: the batch's anchors), none past the highest
/// value shown; else its own
pub(crate) const LINKED: &str = "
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
    /// The squares in view and their indices, kept from frame to frame
    visible: Visible,
}

/// An extrusion layer: its batches (by key) of blocks, with their own feature tables, and the ramp and style they
/// share. What it draws in a frame is a draw list (`isard_core::draw`), a draw per batch in view, which the backend
/// encodes (`render::draw`): the draw's mesh and bindings its batch's handle
pub struct ExtrusionLayer {
    /// The batches, and their handles by key (the keys' order the drawing's)
    batches: Store<Batch>,
    keys: BTreeMap<u32, Handle>,
    /// Shared by the batches
    pub layer: LayerStyle,
    ramp: Option<(Vec<u8>, f32, f32)>,
    /// Its walls show their windows (`setFacades`)
    pub facades: bool,
    /// A raster layer draped on its roofs, or every face (`setDrape`)
    pub drape: Option<DrapeStyle>,
    pipelines: Rc<blocks::Pipelines>,
    /// The network whose node values color the blocks: its id, its values, the highest value shown; the generation of
    /// the link (the batches' groups made again when it changes)
    link: Option<(u32, wgpu::Texture, f32)>,
    generation: u64,
    /// Bound without a link, or without anchors
    empty: (wgpu::Texture, wgpu::Texture),
    /// This frame's draws
    list: DrawList,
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
            batches: Store::default(),
            keys: BTreeMap::new(),
            layer: LayerStyle::default(),
            ramp: None,
            facades: false,
            drape: None,
            pipelines: blocks::Pipelines::of(device, shared),
            link: None,
            generation: 0,
            empty: (values, anchors),
            list: DrawList::default(),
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
        roofs: extrusion::Roofs,
    ) -> Result<(), String> {
        let (min, max) = anchor::bounds(polygons.points).unwrap_or((DVec2::ZERO, DVec2::ZERO));
        let origin = (min + max) / 2.0;
        let mut blocks = extrusion::extrude_in(polygons, origin, None, roofs);
        let chunks = extrusion::chunk_blocks(&mut blocks);
        let mut features = Features::new(device, queue, shared, feature_count, Layout::EXTRUSION)?;

        // Polygon numbers to features
        for vertex in &mut blocks.vertices {
            vertex.feature = feature.get(vertex.feature as usize).copied().unwrap_or(u32::MAX);
        }
        features.set_ramp(
            queue,
            self.ramp.as_ref().map(|(rgba, lo, hi)| (rgba.as_slice(), *lo, *hi)),
        );
        let handle = self.batches.insert(Batch {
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
        });

        // The batch replaced: its handle names nothing from now on
        if let Some(replaced) = self.keys.insert(key, handle) {
            self.batches.remove(replaced);
        }

        Ok(())
    }

    /// The feature tables of one batch, or of all
    pub fn features(&mut self, key: Option<u32>) -> Vec<&mut Features> {
        match key {
            Some(key) => self
                .keys
                .get(&key)
                .and_then(|&handle| self.batches.get_mut(handle))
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
        let Some(batch) = self.keys.get(&key).and_then(|&handle| self.batches.get_mut(handle)) else {
            return Ok(());
        };
        let count = batch.features.count;
        let mut padded = vec![0f32; count * 4];
        let given = anchors.len().min(count * 4);

        padded[..given].copy_from_slice(&anchors[..given]);
        if batch.anchors.is_none() {
            batch.anchors = Some(table::texture(
                device,
                "extrusion anchors",
                wgpu::TextureFormat::Rgba32Float,
                count,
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

    /// Removes the batch `key` (nothing if there is none)
    pub fn remove_batch(&mut self, key: u32) {
        if let Some(handle) = self.keys.remove(&key) {
            self.batches.remove(handle);
        }
    }
}

impl Resources for ExtrusionLayer {
    fn mesh(&self, mesh: Handle) -> Option<(&wgpu::Buffer, &wgpu::Buffer)> {
        self.batches.get(mesh).map(|b| (&b.vertices, &b.indices))
    }

    fn groups(&self, draw: &Draw) -> Option<Groups<'_>> {
        let batch = self.batches.get(draw.bindings)?;

        Some([
            (batch.overlay.group(), None),
            (&batch.features.group, None),
            (&batch.group.as_ref()?.1, None),
        ])
    }
}

impl Layer for ExtrusionLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        let shows = !self.keys.is_empty() && self.layer.shows(frame.camera.zoom);
        // A translucent color too (a feature's, or the ramp's): the faces behind would show through
        let material = Material::Blocks {
            translucent: self.layer.translucent() || self.batches.values().any(|b| b.features.colors_translucent()),
            source: Blocks::Batches,
        };

        // The list made again: the handles of the batches removed since the last one can be given again
        self.list.clear(if shows { material.passes() } else { Passes::NONE });
        self.batches.release();
        if !shows {
            return false;
        }

        let mut batches = std::mem::take(&mut self.batches);
        let drape = frame.drape.zip(self.drape);
        let pad = DVec2::splat(DRAPE_MARGIN);

        // The picking pass numbers the layer's features in turn, batch after batch (out of view or not)
        let mut base = 0u32;

        for &handle in self.keys.values() {
            let Some(batch) = batches.get_mut(handle) else {
                continue;
            };
            let first = base;

            base = base.wrapping_add(batch.features.count as u32);

            let look = Self::look(frame, batch);
            let ranges = batch
                .visible
                .update_nearest_first(&batch.grid, &batch.start, frame.view, look);

            if batch.count == 0 || ranges.is_empty() {
                continue;
            }
            self.list.push(material, (handle, handle), ranges);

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

        false
    }

    fn draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some((&self.list, self))
    }

    fn forget(&mut self, id: u32) {
        if self.link.as_ref().is_some_and(|(network, _, _)| *network == id) {
            self.link(None);
        }
    }

    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        self.list.passes.has(Pass::Pick)
    }

    fn solid(&self) -> bool {
        true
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
    pub fn add_extrusions(&mut self) -> Result<u32, crate::host::Error> {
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
    ) -> Result<(), crate::host::Error> {
        let points = anchor::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        let roofs = extrusion::Roofs {
            shapes: roofs,
            heights: roof_heights,
            metres,
            ..extrusion::Roofs::default()
        };
        let (device, queue, shared) = (self.gpu.device.clone(), self.gpu.queue.clone(), self.shared.clone());

        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.set_batch(
                (&device, &queue, &shared),
                key,
                (&polygons, feature, feature_count),
                roofs,
            )?;
        }

        Ok(())
    }

    /// Whether the buildings of an extrusion layer, or of a vector tiles layer, show their windows on their walls
    #[wasm_bindgen(js_name = setFacades)]
    pub fn set_facades(&mut self, id: u32, on: bool) {
        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.facades = on;
        } else if let Some(layer) = self.layer_mut::<crate::render::layers::vectors::VectorLayer>(id) {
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
    pub fn set_extrusion_anchors(&mut self, id: u32, key: u32, anchors: &[f32]) -> Result<(), crate::host::Error> {
        let (device, queue) = (self.gpu.device.clone(), self.gpu.queue.clone());

        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.set_anchors(&device, &queue, key, anchors)?;
        }

        Ok(())
    }

    /// Removes batch `key` of an extrusion layer (nothing if there is none)
    #[wasm_bindgen(js_name = removeExtrusionBatch)]
    pub fn remove_extrusion_batch(&mut self, id: u32, key: u32) {
        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.remove_batch(key);
        }
    }
}
