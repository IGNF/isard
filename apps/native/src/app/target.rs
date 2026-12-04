//! What the application's layers (the buildings, the labels) ask of the map, whatever draws it: wgpu's engine
//! (`isard_wgpu::Engine`, its methods as they are) or the map on Metal (`metal::Drawing`, through `isard-engine`'s API).
//! The same signatures as the engine's, so that the layers are written once

use isard_core::view::camera::Camera;
use isard_data::style::TileStyles;
use isard_graphic_engine::renderer::picking::Hit;
use isard_layers::vector_tiles::pick::PickedFeature;
use isard_wgpu::Engine;

/// Where a picking request is (`MapTarget::take_pick`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    /// Its pixels not read back yet (or a request given up)
    OnItsWay,
    /// Answered: the feature hit, if any
    Answered(Option<Hit>),
}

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

    /// Streams the tiles of vector tile layer `id` (`Engine::set_vector_tile_loading`)
    fn set_vector_tile_loading(&mut self, id: u32, first_level: u8, deepest: u8, reach: f64);

    /// What the frames since the last call ask for the tiles of vector tile layer `id`: tiles to load, cancel, let go
    fn take_vector_tile_work(&mut self, id: u32) -> isard_graphic_engine::streaming::Work;

    /// A tile asked for failed to come: asked again later (`Engine::vector_tile_failed`)
    fn vector_tile_failed(&mut self, id: u32, key: u32);

    /// Installs a tile made ready (`Engine::set_vector_tile_mesh`); false, nothing installed, if it is no longer
    /// wanted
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
    ) -> Result<bool, String>;

    /// The styles of tile `key`'s features of vector tile layer `id`, without patterns
    fn set_vector_tile_styles(&mut self, id: u32, key: u32, styles: &TileStyles);

    /// Whether vector tile layer `id` keeps the bytes of source tile `source_tile` (level, column, row)
    /// (`Engine::has_vector_tile_source`)
    fn has_vector_tile_source(&mut self, id: u32, source_tile: [u32; 3]) -> bool;

    /// What tells the features of tile `key` of vector tile layer `id` apart for the picking: its source tile, that
    /// tile's bytes (None: kept already), the source layers read, each feature's layer and index there
    /// (`Engine::set_vector_tile_features`); false when neither the tile nor its source is there
    fn set_vector_tile_features(
        &mut self,
        tile: (u32, u32),
        source: ([u32; 3], Option<Box<[u8]>>),
        layer_names: Vec<String>,
        features: &[u32],
    ) -> bool;

    /// Asks what is under a screen point (CSS pixels), within `radius` CSS pixels: the request's number, its answer
    /// a frame or two later (`take_pick`)
    fn request_pick(&mut self, x: f64, y: f64, radius: f64) -> u32;

    /// The answer to picking request `id` once there (then forgotten)
    fn take_pick(&mut self, id: u32) -> Picked;

    /// Feature `index` of tile `node` of vector tile layer `id`, as a picking answered it: its style layer's index and
    /// the feature read from its source tile; None for a tile let go since
    ///
    /// # Errors
    ///
    /// The source tile is malformed
    fn vector_feature(&mut self, id: u32, feature: (u32, u32)) -> Result<Option<(usize, PickedFeature)>, String>;

    /// An empty symbol layer; its id
    fn add_symbols(&mut self) -> Result<u32, String>;

    /// The glyph atlas: `pages` pages of `width` × `height` bytes, made again empty
    fn set_glyph_pages(&mut self, width: i32, height: i32, pages: i32) -> Result<(), String>;

    /// A region of a page of the glyph atlas: `width` × `height` bytes at (`x`, `y`)
    fn update_glyph_page(&mut self, page: i32, x: i32, y: i32, width: i32, height: i32, data: &[u8]);

    /// The style of a symbol layer (`Engine::set_symbol_layer`)
    #[expect(clippy::too_many_arguments, reason = "the engine's API, as the page gives it")]
    fn set_symbol_layer(
        &mut self,
        id: u32,
        size: &[f32],
        opacity: &[f32],
        min_zoom: f64,
        max_zoom: f64,
        visible: bool,
        occluded: bool,
    );

    /// The labels of a symbol layer (`Engine::set_symbols`)
    fn set_symbols(
        &mut self,
        id: u32,
        anchors: &[f64],
        boxes: &[f32],
        styles: &[f32],
        quads: &[f32],
        paths: &[f64],
    ) -> Result<(), String>;

    /// Longitudes and latitudes the view covers, `[west, south, east, north]`
    fn bounds(&self) -> Box<[f64]>;

    /// Places the camera, as the application sets it (`Engine::set_camera`)
    fn set_camera(&mut self, lon: f64, lat: f64, zoom: f64, pitch: f64, bearing: f64);

    /// The Mercator position on the ground under a screen point (CSS pixels)
    fn ground_mercator(&self, x: f64, y: f64) -> Option<glam::DVec2>;

    /// Times the frames' parts on the GPU; whether the GPU can
    fn set_gpu_timing(&mut self, on: bool) -> bool;

    /// The last frame's GPU times (`Engine::gpu_timings`: its number, then three numbers a part); empty untimed
    fn gpu_timings(&self) -> Vec<f64>;

    /// What draws it, as the profile labels it
    fn backend(&self) -> String;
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

    fn set_vector_tile_loading(&mut self, id: u32, first_level: u8, deepest: u8, reach: f64) {
        Engine::set_vector_tile_loading(self, id, first_level, deepest, reach);
    }

    fn take_vector_tile_work(&mut self, id: u32) -> isard_graphic_engine::streaming::Work {
        Engine::take_vector_tile_work(self, id)
    }

    fn vector_tile_failed(&mut self, id: u32, key: u32) {
        Engine::vector_tile_failed(self, id, key);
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
    ) -> Result<bool, String> {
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

    fn set_vector_tile_styles(&mut self, id: u32, key: u32, styles: &TileStyles) {
        Engine::set_vector_tile_styles(self, id, key, &styles.to_floats(), &[]);
    }

    fn has_vector_tile_source(&mut self, id: u32, [z, x, y]: [u32; 3]) -> bool {
        Engine::has_vector_tile_source(self, id, z, x, y)
    }

    fn set_vector_tile_features(
        &mut self,
        (id, key): (u32, u32),
        (source_tile, source): ([u32; 3], Option<Box<[u8]>>),
        layer_names: Vec<String>,
        features: &[u32],
    ) -> bool {
        // Its only error, a source tile not of three numbers, cannot happen with an array of three
        matches!(
            Engine::set_vector_tile_features(self, id, key, &source_tile, source, layer_names, features),
            Ok(true)
        )
    }

    fn request_pick(&mut self, x: f64, y: f64, radius: f64) -> u32 {
        Engine::request_pick(self, x, y, Some(radius), None)
    }

    fn take_pick(&mut self, id: u32) -> Picked {
        Engine::take_pick(self, id).map_or(Picked::OnItsWay, |answer| Picked::Answered(answer.hit))
    }

    fn vector_feature(&mut self, id: u32, (node, index): (u32, u32)) -> Result<Option<(usize, PickedFeature)>, String> {
        Engine::vector_feature(self, id, node, index).map_err(|error| error.to_string())
    }

    fn add_symbols(&mut self) -> Result<u32, String> {
        Engine::add_symbols(self)
    }

    fn set_glyph_pages(&mut self, width: i32, height: i32, pages: i32) -> Result<(), String> {
        Engine::set_glyph_pages(self, width, height, pages)
    }

    fn update_glyph_page(&mut self, page: i32, x: i32, y: i32, width: i32, height: i32, data: &[u8]) {
        Engine::update_glyph_page(self, page, x, y, width, height, data);
    }

    fn set_symbol_layer(
        &mut self,
        id: u32,
        size: &[f32],
        opacity: &[f32],
        min_zoom: f64,
        max_zoom: f64,
        visible: bool,
        occluded: bool,
    ) {
        Engine::set_symbol_layer(self, id, size, opacity, min_zoom, max_zoom, visible, occluded);
    }

    fn set_symbols(
        &mut self,
        id: u32,
        anchors: &[f64],
        boxes: &[f32],
        styles: &[f32],
        quads: &[f32],
        paths: &[f64],
    ) -> Result<(), String> {
        Engine::set_symbols(self, id, anchors, boxes, styles, quads, paths)
    }

    fn bounds(&self) -> Box<[f64]> {
        Engine::bounds(self)
    }

    fn set_camera(&mut self, lon: f64, lat: f64, zoom: f64, pitch: f64, bearing: f64) {
        Engine::set_camera(self, lon, lat, zoom, pitch, bearing);
    }

    fn ground_mercator(&self, x: f64, y: f64) -> Option<glam::DVec2> {
        Engine::ground_mercator(self, x, y)
    }

    fn set_gpu_timing(&mut self, on: bool) -> bool {
        Engine::set_gpu_timing(self, on)
    }

    fn gpu_timings(&self) -> Vec<f64> {
        Engine::gpu_timings(self)
    }

    fn backend(&self) -> String {
        Engine::backend(self)
    }
}
