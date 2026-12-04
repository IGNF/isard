//! The map's API without a GPU nor a page: what a host hands the map's layers (a vector tile's mesh, a vector layer's
//! style layers, a feature layer's style) from flat arrays, as the page and the native application give them, and
//! what the map tells back (the vector tiles in view). Any backend's engine calls it on its map (wgpu's JavaScript
//! API, the native application on Metal); the layers are reached as the scene's (`Layers::scene_layer_mut`)

use crate::host::Error;
use crate::layer::LayerState;
use crate::map::{Map, Slot};
use glam::DVec2;
use isard_core::view::tiles::{Previous, TileId, select_lifted};
use isard_data::style::layer::LayerRule;
use isard_graphic_engine::renderer::picking::{Drawn, Hit, Nodes};
use isard_graphic_engine::scene::shapes::Polygons;
use isard_graphic_engine::scene::sublayers::ranges;
use isard_layers::city::extrusion::Roofs;
use isard_layers::vector_tiles::mesh::TileFills;
use isard_rhi::memory::Gpu;
use isard_scene::cartography::vectors::{ReadyTile, VectorLayer};
use isard_scene::features::Features;

/// A vector tile made ready for the GPU by a tessellation (the native application's threads, the page's module): its
/// fills' polygons (their points in the tile's Mercator, their rings and polygons, the feature of each, where each
/// sublayer's start), its vertices and indices with their ranges per sublayer, whether its fills stand as prisms, its
/// lines' pieces, table and ranges, its blocks, its bounds (two corners, Mercator) and the sublayer of each feature
pub struct TileMesh<'a> {
    /// The fills' polygons' points (x, y each, the tile's Mercator)
    pub points: &'a [f64],
    /// Where each ring starts among the points
    pub ring_start: &'a [u32],
    /// Where each polygon starts among the rings
    pub polygon_start: &'a [u32],
    /// The feature of each polygon
    pub polygon_feature: &'a [u32],
    /// Where each sublayer's polygons start
    pub fill_start: &'a [u32],
    /// Its vertices, as the tessellation laid them
    pub vertices: &'a [u8],
    /// Its triangles' indices
    pub indices: &'a [u32],
    /// The fills' index ranges per sublayer (first and end each)
    pub fill_ranges: &'a [u32],
    /// Its fills stand as prisms (in relief)
    pub prism: bool,
    /// Its lines' pieces
    pub pieces: &'a [u8],
    /// Its lines' table (the parts' lengths)
    pub line_table: &'a [f32],
    /// The lines' piece ranges per sublayer
    pub line_ranges: &'a [u32],
    /// Its extrusions' vertices
    pub blocks: &'a [u8],
    /// Its extrusions' indices
    pub block_indices: &'a [u32],
    /// The extrusions' index ranges per sublayer
    pub block_ranges: &'a [u32],
    /// Its bounds: two corners (Mercator)
    pub bounds: &'a [f64],
    /// The sublayer of each feature
    pub feature_sublayer: &'a [u16],
}

impl<L: LayerState + ?Sized, C> Map<L, C> {
    /// The rules of the style layers of vector tile layer `id`, in drawing order (`isard_layers::vector_tiles::rules`)
    pub fn set_vector_style_layers(&mut self, id: u32, rules: Vec<LayerRule>) {
        if let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) {
            layer.rules = rules;
        }
    }

    /// Whether vector tile layer `id` is shown at all (the application's toggle), and whether its fills and lines are
    /// draped by a raster layer in their place (not drawn as geometry)
    pub fn set_vector_layer_shown(&mut self, id: u32, shown: bool, flat_draped: bool) {
        if let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) {
            (layer.shown, layer.flat_draped) = (shown, flat_draped);
        }
    }

    /// Installs tile `key` of vector tile layer `id` as `mesh` made it ready, its buffers written into `gpu`'s memory;
    /// false, nothing installed, when the layer's streaming no longer waits for it (cancelled meanwhile)
    ///
    /// # Errors
    ///
    /// A buffer past the GPU's limits
    pub fn set_vector_tile_mesh(
        &mut self,
        gpu: &dyn Gpu,
        (id, key): (u32, u32),
        mesh: &TileMesh<'_>,
    ) -> Result<bool, Error> {
        if !self.awaits_vector_tile(id, key) {
            return Ok(false);
        }

        let points = isard_graphic_engine::scene::points(mesh.points);
        let corner = |k: usize| {
            DVec2::new(
                mesh.bounds.get(k).copied().unwrap_or(0.0),
                mesh.bounds.get(k + 1).copied().unwrap_or(0.0),
            )
        };
        let ready = ReadyTile {
            vertices: mesh.vertices,
            indices: mesh.indices,
            fill_ranges: ranges::<2>(mesh.fill_ranges),
            prism: mesh.prism,
            pieces: mesh.pieces,
            line_table: mesh.line_table,
            line_ranges: ranges::<1>(mesh.line_ranges).into_iter().map(|[r]| r).collect(),
            blocks: mesh.blocks,
            block_indices: mesh.block_indices,
            block_ranges: ranges::<1>(mesh.block_ranges).into_iter().map(|[r]| r).collect(),
            min: corner(0),
            max: corner(2),
        };
        let fills = TileFills {
            polygons: Polygons {
                points: &points,
                ring_start: mesh.ring_start,
                polygon_start: mesh.polygon_start,
            },
            feature: mesh.polygon_feature,
            start: mesh.fill_start,
            raised: &[],
            // Its blocks already made
            tile: None,
            roofs: Roofs::default(),
        };

        let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) else {
            return Ok(false);
        };

        layer.install(gpu, key, &ready, (&fills, mesh.feature_sublayer))?;

        let bytes = layer.tile_bytes(key);

        self.vector_tile_arrived(id, key, bytes);

        Ok(true)
    }

    /// What tells the features of tile `key` of vector tile layer `id` apart for the picking: its source tile (level,
    /// column, row) and its MVT bytes (None: those another tile of the same source tile keeps, `vector_tile_source`), the source layers its
    /// style read, each feature's layer and index there (`isard_layers::vector_tiles::pick::TileFeatures`); false
    /// when neither the tile nor its source is there (let go meanwhile)
    pub fn set_vector_tile_features(
        &mut self,
        (id, key): (u32, u32),
        (source_tile, source): ([u32; 3], Option<std::sync::Arc<[u8]>>),
        layer_names: Vec<String>,
        features: &[u32],
    ) -> bool {
        let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) else {
            return false;
        };
        let Some(source) = source.or_else(|| layer.source_tile(source_tile)) else {
            return false;
        };

        layer.set_tile_features(
            key,
            isard_layers::vector_tiles::pick::TileFeatures {
                source_tile,
                source,
                layer_names,
                features: features.to_vec(),
            },
        );

        true
    }

    /// Whether vector tile layer `id` keeps the bytes of source tile `source_tile` (level, column, row: a tile cut from
    /// it is there)
    pub fn has_vector_tile_source(&mut self, id: u32, source_tile: [u32; 3]) -> bool {
        self.layers
            .scene_layer_mut::<VectorLayer>(id)
            .is_some_and(|layer| layer.source_tile(source_tile).is_some())
    }

    /// The layers a picking pass draws (those of `only`, if given; with `ids`, those drawing the features' ids the
    /// effects read): their ids and places among the layers, in the frame's order; None without one or past 255 (their
    /// ordinal goes in the alpha channel)
    #[must_use]
    pub fn pick_slots(&self, only: Option<&[u32]>, ids: bool) -> Option<Vec<(u32, usize)>> {
        let slots: Vec<(u32, usize)> = self
            .layers
            .iter()
            .enumerate()
            .filter(|(_, (id, slot))| {
                only.is_none_or(|o| o.contains(id))
                    && matches!(slot, Slot::Layer(layer) if if ids { layer.has_ids() } else { layer.pickable() })
            })
            .map(|(i, (id, _))| (*id, i))
            .collect();

        (!slots.is_empty() && slots.len() <= 255).then_some(slots)
    }

    /// The layers of `slots` (`pick_slots`') with how the last frame numbered their features: what a picking pass
    /// drawn keeps until its answer (`picking::Drawn::layers`)
    #[must_use]
    pub fn pick_numbering(&self, slots: &[(u32, usize)]) -> Vec<(u32, Option<Nodes>)> {
        slots
            .iter()
            .map(|&(id, slot)| {
                let nodes = match self.layers.get(slot) {
                    Some((_, Slot::Layer(layer))) => layer.pick_nodes(),
                    _ => None,
                };

                (id, nodes)
            })
            .collect()
    }

    /// The feature a picking answers: the one `pixels` (the block of pass `drawn`, read back) show on a layer still
    /// there, else the one picked on the CPU on the ground at `ground` (Mercator: the fills), among `only` if given
    #[must_use]
    pub fn picked(&self, drawn: Option<(&Drawn, &[u8])>, ground: Option<DVec2>, only: Option<&[u32]>) -> Option<Hit> {
        drawn
            .filter(|(_, pixels)| !pixels.is_empty())
            .and_then(|(drawn, pixels)| drawn.hit(pixels))
            .filter(|hit| self.layers.iter().any(|(id, _)| *id == hit.layer))
            .or_else(|| self.picked_on_the_ground(ground?, only))
    }

    /// The feature picked on the CPU at Mercator `m` (the fills), the topmost layer's, among `only` if given
    fn picked_on_the_ground(&self, m: DVec2, only: Option<&[u32]>) -> Option<Hit> {
        let zoom = self.nav.camera.zoom;

        self.layers.iter().rev().find_map(|(id, slot)| match slot {
            Slot::Layer(layer) if only.is_none_or(|o| o.contains(id)) => {
                layer.pick_ground(m, zoom).map(|(node, index)| Hit {
                    layer: *id,
                    node,
                    index,
                })
            }
            Slot::Layer(_) | Slot::Raster(_) => None,
        })
    }

    /// Feature `index` of tile `node` of vector tile layer `id` (a picking's answer): its sublayer, source layer and
    /// properties, read from the tile's source; None for a tile let go
    ///
    /// # Errors
    ///
    /// The source tile is malformed
    pub fn vector_feature(
        &mut self,
        id: u32,
        (node, index): (u32, u32),
    ) -> Result<Option<(usize, isard_layers::vector_tiles::pick::PickedFeature)>, isard_layers::vector_tiles::mvt::Error>
    {
        match self.layers.scene_layer_mut::<VectorLayer>(id) {
            Some(layer) => layer.feature(node, index),
            None => Ok(None),
        }
    }

    /// Runs `f` on the features of feature layer `id` (lines, circles, fills, volumes: theirs; extrusions and vector
    /// tiles: those of batch or tile `key`, every one's without), `gpu` writing what they hold
    pub fn with_features(&mut self, id: u32, key: Option<u32>, mut f: impl FnMut(&mut Features)) {
        use isard_scene::city::extrusions::ExtrusionLayer;
        use isard_scene::city::volumes::VolumeLayer;
        use isard_scene::data::{circles::CircleLayer, fills::FillLayer, lines::LineLayer};

        let Some((_, Slot::Layer(layer))) = self.layers.iter_mut().find(|(i, _)| *i == id) else {
            return;
        };
        let Some(scene) = layer.scene_mut() else {
            return;
        };

        if let Some(layer) = scene.downcast_mut::<LineLayer>() {
            f(&mut layer.features);
        } else if let Some(layer) = scene.downcast_mut::<CircleLayer>() {
            f(&mut layer.features);
        } else if let Some(layer) = scene.downcast_mut::<FillLayer>() {
            f(&mut layer.features);
        } else if let Some(layer) = scene.downcast_mut::<VolumeLayer>() {
            f(&mut layer.features);
        } else if let Some(layer) = scene.downcast_mut::<ExtrusionLayer>() {
            layer.features(key).into_iter().for_each(&mut f);
        } else if let Some(layer) = scene.downcast_mut::<VectorLayer>() {
            layer.features(key).into_iter().for_each(&mut f);
        }
    }

    /// The style of feature layer `id`'s features (`Features::set_style`)
    pub fn set_feature_style(&mut self, gpu: &dyn Gpu, (id, key): (u32, Option<u32>), style: &[f32]) {
        self.with_features(id, key, |features| features.set_style(gpu, style));
    }

    /// The texels of the features of tile `key` of vector tile layer `id`, as `isard_graphic_engine::renderer` packs
    /// their styles; ignored if they are not the tile's features
    pub fn set_vector_tile_texels(&mut self, gpu: &dyn Gpu, (id, key): (u32, u32), texels: &[[f32; 4]]) {
        self.with_features(id, Some(key), |features| features.set_texels(gpu, texels));
    }

    /// The tiles from `min_z` to `max_z` the view of the last frame (or the camera's) wants, `reach` its distance in
    /// tiles (`select_lifted`), those of `previous` (z, x, y each) held while their children load: z, x, y each, the most
    /// urgent first. A WFS's tiles (`followWfs`); the vector tiles are streamed (`vector_tiles`)
    #[must_use]
    pub fn vector_tiles_in_view(&self, (min_z, max_z): (u8, u8), reach: f64, previous: &[u32]) -> Vec<u32> {
        let view = self.nav.drawn.clone().unwrap_or_else(|| self.nav.camera.view());
        let mut held = Previous::default();

        held.hold(
            previous
                .as_chunks::<3>()
                .0
                .iter()
                .map(|&[z, x, y]| TileId::new(z as u8, x, y)),
        );

        let mut tiles = select_lifted(
            &view,
            (min_z, max_z),
            2.0 * isard_scene::ground::TILE_PX,
            reach,
            (&self.nav.relief_tops, &held),
        );

        tiles.sort_by(|a, b| a.priority.total_cmp(&b.priority));
        tiles
            .into_iter()
            .flat_map(|t| [u32::from(t.tile.z), t.tile.x, t.tile.y])
            .collect()
    }
}
