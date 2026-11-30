//! The map's API without a GPU nor a page: what a host hands the map's layers (a vector tile's mesh, a vector layer's
//! style layers, a feature layer's style) from flat arrays, as the page and the native application give them, and
//! what the map tells back (the vector tiles in view). Any backend's engine calls it on its map (wgpu's JavaScript
//! API, the native application on Metal); the layers are reached as the scene's (`Layers::scene_layer_mut`)

use crate::host::Error;
use crate::layer::LayerState;
use crate::map::Map;
use glam::DVec2;
use isard_core::cartography::vector_layer::{Sublayer, SublayerArrays, ranges};
use isard_core::cartography::vector_tiles::{self, TileFills};
use isard_core::city::extrusion::Roofs;
use isard_core::draw::gpu::Gpu;
use isard_core::mesh::shapes::Polygons;
use isard_core::view::tiles::{Previous, TileId, select_lifted};
use isard_data::style::TileStyles;
use isard_graphic_engine::renderer::{PatternPlace, feature_texels};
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
    /// The style layers of vector tile layer `id`, in drawing order, from their arrays (`Sublayer::parse`)
    pub fn set_vector_sublayers(&mut self, id: u32, arrays: &SublayerArrays<'_>) {
        let sublayers = Sublayer::parse(arrays);

        if let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) {
            layer.sublayers = sublayers;
        }
    }

    /// Installs tile `key` of vector tile layer `id` as `mesh` made it ready, its buffers written into `gpu`'s memory
    ///
    /// # Errors
    ///
    /// A buffer past the GPU's limits
    pub fn set_vector_tile_mesh(
        &mut self,
        gpu: &dyn Gpu,
        (id, key): (u32, u32),
        mesh: &TileMesh<'_>,
    ) -> Result<(), Error> {
        let points = vector_tiles::points(mesh.points);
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

        if let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) {
            layer.install(gpu, key, &ready, (&fills, mesh.feature_sublayer))?;
        }

        Ok(())
    }

    /// Removes tile `key` of vector tile layer `id` (nothing if there is none); `keep`: kept on the GPU, not drawn,
    /// until `restore_vector_tile` shows it again or the map's memory budget unloads it (else freed, a kept one too)
    pub fn remove_vector_tile(&mut self, id: u32, key: u32, keep: bool) {
        let frame = self.frame;

        if let Some(layer) = self.layers.scene_layer_mut::<VectorLayer>(id) {
            layer.remove(key, keep, frame);
        }
    }

    /// Shows again tile `key` of vector tile layer `id`, kept by `remove_vector_tile`: false if it is not kept (never,
    /// or unloaded since)
    pub fn restore_vector_tile(&mut self, id: u32, key: u32) -> bool {
        self.layers
            .scene_layer_mut::<VectorLayer>(id)
            .is_some_and(|layer| layer.restore(key))
    }

    /// Runs `f` on the features of feature layer `id` (lines, circles, fills, volumes: theirs; extrusions and vector
    /// tiles: those of batch or tile `key`, every one's without), `gpu` writing what they hold
    pub fn with_features(&mut self, id: u32, key: Option<u32>, mut f: impl FnMut(&mut Features)) {
        use isard_scene::city::extrusions::ExtrusionLayer;
        use isard_scene::city::volumes::VolumeLayer;
        use isard_scene::data::{circles::CircleLayer, fills::FillLayer, lines::LineLayer};

        let Some((_, crate::map::Slot::Layer(layer))) = self.layers.iter_mut().find(|(i, _)| *i == id) else {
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

    /// The styles of the features of tile `key` of vector tile layer `id`, packed into the texels its shader reads
    /// (`renderer::feature_texels`), their patterns where the page placed them in the icon atlas (`places`, by the
    /// patterns' index); ignored if they are not the tile's features
    pub fn set_vector_tile_styles(
        &mut self,
        gpu: &dyn Gpu,
        (id, key): (u32, u32),
        styles: &TileStyles,
        places: &[PatternPlace],
    ) {
        let texels = feature_texels(styles, places);

        self.with_features(id, Some(key), |features| features.set_texels(gpu, &texels));
    }

    /// The vector tiles from `min_z` to `max_z` the view of the last frame (or the camera's) wants, `reach` its
    /// distance in tiles (`select_lifted`), those of `previous` (z, x, y each) held while their children load: z, x, y
    /// each, the most urgent first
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
