//! What the application's layers (the buildings, the labels) ask of the map, whatever draws it: wgpu's engine
//! (`isard_wgpu::Engine`, its methods as they are) or the map on Metal (`metal::Drawing`, through `isard-engine`'s API).
//! The same signatures as the engine's, so that the layers are written once

use isard_core::view::camera::Camera;
use isard_wgpu::Engine;

/// The map the application's layers feed
pub trait MapTarget {
    /// An empty layer of vector tiles; its id
    fn add_vector_tiles(&mut self) -> Result<u32, String>;

    /// The style layers of vector tile layer `id` (`Engine::set_vector_sublayers`)
    #[expect(clippy::too_many_arguments, reason = "the engine's API, as the page gives it")]
    fn set_vector_sublayers(
        &mut self,
        id: u32,
        kinds: &[u8],
        zooms: &[f64],
        visible: &[u8],
        dashes: &[f32],
        opacities: &[f32],
        caps: &[u8],
        lit: &[u8],
        joins: &[f32],
        translates: &[f32],
        patterned: &[u8],
    );

    /// The camera as set or moved
    fn camera_as_moved(&self) -> Camera;

    /// The vector tiles the view wants (`Engine::vector_tiles_in_view`)
    fn vector_tiles_in_view(&self, min_z: u8, max_z: u8, reach: f64, previous: &[u32]) -> Vec<u32>;

    /// Shows again a tile kept on the GPU; false if it is not kept
    fn restore_vector_tile(&mut self, id: u32, key: u32) -> bool;

    /// Removes a tile, kept on the GPU if `keep`
    fn remove_vector_tile(&mut self, id: u32, key: u32, keep: bool);

    /// Installs a tile made ready (`Engine::set_vector_tile_mesh`)
    ///
    /// # Errors
    ///
    /// A buffer past the GPU's limits
    #[expect(clippy::too_many_arguments, reason = "the engine's API, as the page gives it")]
    fn set_vector_tile_mesh(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        polygon_feature: &[u32],
        fill_start: &[u32],
        vertices: &[u8],
        indices: &[u32],
        fill_ranges: &[u32],
        prism: bool,
        pieces: &[u8],
        line_table: &[f32],
        line_ranges: &[u32],
        blocks: &[u8],
        block_indices: &[u32],
        block_ranges: &[u32],
        bounds: &[f64],
        feature_sublayer: &[u16],
    ) -> Result<(), String>;

    /// The style of a feature layer's features (of tile `key` of a vector layer)
    fn set_feature_style(&mut self, id: u32, style: &[f32], key: Option<u32>);
}

impl MapTarget for Engine {
    fn add_vector_tiles(&mut self) -> Result<u32, String> {
        Engine::add_vector_tiles(self)
    }

    fn set_vector_sublayers(
        &mut self,
        id: u32,
        kinds: &[u8],
        zooms: &[f64],
        visible: &[u8],
        dashes: &[f32],
        opacities: &[f32],
        caps: &[u8],
        lit: &[u8],
        joins: &[f32],
        translates: &[f32],
        patterned: &[u8],
    ) {
        Engine::set_vector_sublayers(
            self, id, kinds, zooms, visible, dashes, opacities, caps, lit, joins, translates, patterned,
        );
    }

    fn camera_as_moved(&self) -> Camera {
        Engine::camera_as_moved(self)
    }

    fn vector_tiles_in_view(&self, min_z: u8, max_z: u8, reach: f64, previous: &[u32]) -> Vec<u32> {
        Engine::vector_tiles_in_view(self, min_z, max_z, reach, previous)
    }

    fn restore_vector_tile(&mut self, id: u32, key: u32) -> bool {
        Engine::restore_vector_tile(self, id, key)
    }

    fn remove_vector_tile(&mut self, id: u32, key: u32, keep: bool) {
        Engine::remove_vector_tile(self, id, key, keep);
    }

    fn set_vector_tile_mesh(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        polygon_feature: &[u32],
        fill_start: &[u32],
        vertices: &[u8],
        indices: &[u32],
        fill_ranges: &[u32],
        prism: bool,
        pieces: &[u8],
        line_table: &[f32],
        line_ranges: &[u32],
        blocks: &[u8],
        block_indices: &[u32],
        block_ranges: &[u32],
        bounds: &[f64],
        feature_sublayer: &[u16],
    ) -> Result<(), String> {
        Engine::set_vector_tile_mesh(
            self,
            id,
            key,
            points,
            ring_start,
            polygon_start,
            polygon_feature,
            fill_start,
            vertices,
            indices,
            fill_ranges,
            prism,
            pieces,
            line_table,
            line_ranges,
            blocks,
            block_indices,
            block_ranges,
            bounds,
            feature_sublayer,
        )
    }

    fn set_feature_style(&mut self, id: u32, style: &[f32], key: Option<u32>) {
        Engine::set_feature_style(self, id, style, key);
    }
}
