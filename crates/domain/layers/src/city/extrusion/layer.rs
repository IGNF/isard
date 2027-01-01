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
//! The blocks of a batch are sorted by square of a grid over their centroids (`extrusion::chunk_blocks`), each one's
//! triangles together: only the squares in view are drawn, a batch of a whole city as a tile's.
//!
//! Linked to a network layer (`linkExtrusionNetwork`), each block takes the travel time to it from the network's node
//! values (two nodes and the cost from each, per block: `setExtrusionAnchors`), so that the buildings recolor with the
//! network in the same frame, at no cost.
//!
//! A raster layer draped on it (`setDrape`) colors its roofs, or every face: each batch reads the raster's tiles
//! through its overlay (`Overlay::prepare_draped`).

use crate::Frame;
use crate::city::extrusion;
use glam::DVec2;
use isard_data::style::layer::LayerStyle;
use isard_graphic_engine::renderer::draw::{Bindings, Blocks, Draw, DrawList, Material, Mesh, Pass, Passes, Resources};
use isard_graphic_engine::renderer::feature_tables::{FeatureTables, Layout};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::overlay::{DRAPE_MARGIN, DrapeStyle, Overlay};
use isard_graphic_engine::scene::pieces::Grid;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_graphic_engine::scene::world_shift;
use isard_map::camera::visible;
use isard_map::camera::visible::{Look, Visible};
use isard_map::map::layer::FrameScene;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Table, TableFormat};
use isard_rhi::memory::{Group, Handle, Slots as Store};
use std::collections::BTreeMap;
use std::rc::Rc;

/// Highest block above its ground, metres, to bound the batches in view (the tallest towers are lower)
const MAX_HEIGHT: f64 = 1000.0;

/// A batch's own uniforms, as `extrusions.wgsl` reads them (the vector tiles' blocks' too)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BlockUniforms {
    /// The facades shown, a network linked, the highest value it colors by, the night
    pub params: [f32; 4],
    /// The patterns' origin, the zoom and the atlas's size (the vector tiles' blocks; none here)
    pub pattern: [f32; 4],
    /// The zoom (the vector tiles' blocks; none here)
    pub zoom: [f32; 4],
}

/// A batch of blocks: its feature tables, its anchor, its blocks sorted by square. What it keeps on the GPU is by
/// handle (`isard_rhi::memory`), but its overlay (on the relief's and the rasters' pools)
struct Batch {
    features: FeatureTables,
    overlay: Overlay,
    /// Its uniforms, its anchors on the linked network (RGBA32F per feature: node A, node B, the costs from them)
    uniforms: Buffer,
    anchors: Option<Table>,
    vertices: Buffer,
    indices: Buffer,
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
/// share. What it draws in a frame is a draw list (`isard_graphic_engine::renderer::draw`), a draw per batch in view, which the
/// renderer encodes (`renderer::frame::nodes`): the draw's mesh and bindings its batch's handle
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
    /// The network whose node values color the blocks: its id, its values, the highest value shown
    link: Option<(u32, Rc<Table>, f32)>,
    /// Bound without a link, or without anchors
    empty: (Table, Table),
    /// This frame's draws
    list: DrawList,
}

impl ExtrusionLayer {
    /// An empty layer, its empty tables made in `gpu`: no batch until `set_batch`
    #[must_use]
    pub fn new(gpu: &dyn Gpu) -> Self {
        let (Ok(values), Ok(anchors)) = (
            gpu.table(TableFormat::R32Float, 1),
            gpu.table(TableFormat::Rgba32Float, 1),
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
            link: None,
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
        gpu: &dyn Gpu,
        key: u32,
        (polygons, feature, feature_count): (&Polygons, &[u32], usize),
        roofs: extrusion::Roofs,
    ) -> Result<(), String> {
        let (min, max) = isard_graphic_engine::scene::bounds(polygons.points).unwrap_or((DVec2::ZERO, DVec2::ZERO));
        let origin = (min + max) / 2.0;
        let mut blocks = extrusion::extrude_in(polygons, origin, None, roofs);
        let chunks = extrusion::chunk_blocks(&mut blocks);
        let mut features = FeatureTables::new(gpu, feature_count, Layout::EXTRUSION)?;

        // Polygon numbers to features
        for vertex in &mut blocks.vertices {
            vertex.feature = feature.get(vertex.feature as usize).copied().unwrap_or(u32::MAX);
        }
        features.set_ramp(
            gpu,
            self.ramp.as_ref().map(|(rgba, lo, hi)| (rgba.as_slice(), *lo, *hi)),
        );
        let handle = self.batches.insert(Batch {
            features,
            overlay: Overlay::new(gpu),
            uniforms: gpu.uniforms(size_of::<BlockUniforms>() as u64),
            anchors: None,
            vertices: gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&blocks.vertices)),
            indices: gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(&blocks.indices)),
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
    pub fn features(&mut self, key: Option<u32>) -> Vec<&mut FeatureTables> {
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
    pub fn set_ramp(&mut self, gpu: &dyn Gpu, ramp: Option<(&[u8], f32, f32)>) {
        self.ramp = ramp.map(|(rgba, lo, hi)| (rgba.to_vec(), lo, hi));
        for b in self.batches.values_mut() {
            b.features.set_ramp(gpu, ramp);
        }
    }

    /// Colors the blocks by the node values of a network (its id, its values, the highest value shown), or by their
    /// own (None)
    pub fn link(&mut self, link: Option<(u32, Rc<Table>, f32)>) {
        self.link = link;
    }

    /// Per feature of batch `key`: the two network nodes and the costs from them (4 floats per feature)
    ///
    /// # Errors
    ///
    /// When the batch's features need a table past the GPU's largest texture
    pub fn set_anchors(&mut self, gpu: &dyn Gpu, key: u32, anchors: &[f32]) -> Result<(), String> {
        let Some(batch) = self.keys.get(&key).and_then(|&handle| self.batches.get_mut(handle)) else {
            return Ok(());
        };
        let count = batch.features.count;
        let mut padded = vec![0f32; count * 4];
        let given = anchors.len().min(count * 4);

        padded[..given].copy_from_slice(&anchors[..given]);
        if batch.anchors.is_none() {
            batch.anchors = Some(gpu.table(TableFormat::Rgba32Float, count)?);
        }
        if let Some(table) = &batch.anchors {
            gpu.write_table(table, bytemuck::cast_slice(&padded));
        }

        Ok(())
    }

    /// A batch's group (3), described: its uniforms, the linked network's values and its anchors, else the empty
    /// tables
    fn batch_group<'a>(&'a self, batch: &'a Batch) -> Group<'a> {
        let values = self.link.as_ref().map_or(&self.empty.0, |(_, values, _)| values);
        let anchors = batch.anchors.as_ref().unwrap_or(&self.empty.1);

        Group::new(&batch.uniforms, &[Some(values.object()), Some(anchors.object())])
    }

    /// How a batch looks for its squares in view: its blocks stand on the relief, up to `MAX_HEIGHT` above it, and
    /// reach `reach` out of their centroids
    fn look(frame: &Frame, batch: &Batch) -> Look {
        let exaggeration = frame.relief.map(|relief| relief.exaggeration);
        let (low, high) = visible::heights(frame.view, exaggeration);
        let heights = (
            low,
            high + MAX_HEIGHT * frame.view.vertical * f64::from(exaggeration.unwrap_or(1.0)),
        );

        Look {
            heights,
            world_shift: world_shift(batch.origin, frame.view.center),
            margin: batch.reach,
            inside_far_plane: true,
        }
    }

    /// Removes the batch `key` (nothing if there is none)
    pub fn remove_batch(&mut self, key: u32) {
        if let Some(handle) = self.keys.remove(&key) {
            self.batches.remove(handle);
        }
    }

    /// Whether it draws at `zoom`: it has batches, it is shown and in its zooms
    fn shows(&self, zoom: f64) -> bool {
        !self.keys.is_empty() && self.layer.shows(zoom)
    }

    /// Its draws of `frame`, made again; whether it still loads (never: its batches are given)
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        let shows = self.shows(frame.camera.zoom);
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
            batch.features.prepare(frame.gpu, frame.camera.zoom, frame.pixel_ratio);
            batch.overlay.pick_base = first;
            batch
                .overlay
                .prepare_draped(frame, batch.origin, (batch.min - pad, batch.max + pad), drape);

            let linked = self.link.as_ref().filter(|_| batch.anchors.is_some());

            frame.gpu.write(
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
        }
        self.batches = batches;

        false
    }

    /// This frame's draws
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// Network layer `id` removed: the blocks colored by their own values again if it was the one linked
    pub fn forget_network(&mut self, id: u32) {
        if self.link.as_ref().is_some_and(|(network, _, _)| *network == id) {
            self.link(None);
        }
    }
}

impl isard_map::map::layer::Layer for ExtrusionLayer {
    fn update(&mut self, frame: &crate::Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        Self::prepare(self, frame)
    }

    /// Its list of the frame (`update`'s), its handles its own
    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        scene.layers.push(Listed {
            list: Self::list(self),
            resources: self,
            layering,
        });
    }

    fn solid(&self, zoom: f64) -> bool {
        self.shows(zoom)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn forget(&mut self, id: u32) {
        self.forget_network(id);
    }

    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn set_drape(&mut self, drape: Option<DrapeStyle>) {
        self.drape = drape;
    }

    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }
}

impl Resources for ExtrusionLayer {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        self.batches.get(draw.mesh).map(|b| Mesh {
            vertices: Some(&b.vertices),
            indices: Some(&b.indices),
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        let batch = self.batches.get(draw.bindings)?;

        Some(Bindings::Blocks {
            overlay: batch.overlay.bindings(),
            features: batch.features.bindings(),
            batch: self.batch_group(batch),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blocks_material_reads_the_blocks_vertex() {
        let vertices = Material::Blocks {
            translucent: false,
            source: Blocks::Batches,
        }
        .vertices();

        assert_eq!(vertices.buffers[0].stride as usize, size_of::<extrusion::Block>());
    }
}
