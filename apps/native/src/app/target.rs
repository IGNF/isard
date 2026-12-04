//! What the application's layers (the buildings, the labels) ask of the map, whatever draws it: wgpu's engine
//! (`isard_wgpu::Engine`, its methods as they are) or the map on Metal (`metal::Drawing`, through `isard-engine`'s API).
//! The same signatures as the engine's, so that the layers are written once

use isard_core::view::camera::Camera;
use isard_graphic_engine::renderer::picking::Hit;
use isard_layers::city::RoofMode;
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

    /// The style layers of vector tile layer `id`, as JSON, and which glow (`Engine::set_vector_style_layers`)
    ///
    /// # Errors
    ///
    /// The layers are not a JSON array of layers drawn as vectors, or `lit` is not one number per layer
    fn set_vector_style_layers(&mut self, id: u32, layers: &str, lit: &[u8]) -> Result<(), String>;

    /// The camera as set or moved
    fn camera_as_moved(&self) -> Camera;

    /// Streams the tiles of vector tile layer `id` (`Engine::set_vector_tile_loading`)
    fn set_vector_tile_loading(&mut self, id: u32, first_level: u8, deepest: u8, reach: f64);

    /// Where the tiles of vector tile layer `id` are prepared (`Engine::set_vector_tile_tasks`)
    fn set_vector_tile_tasks(&mut self, id: u32, tasks: Box<dyn isard_system::Tasks>);

    /// The style the tiles of vector tile layer `id` are prepared under: its layers drawn (JSON), its source's tile URL
    /// and deepest level, its roofs (`Engine::set_vector_tile_style`)
    fn set_vector_tile_style(&mut self, id: u32, layers: &str, source: (&str, u8), roofs: RoofMode);

    /// Whether vector tiles are on their way: asked of their tasks, or come and not uploaded yet
    fn vector_tiles_loading(&self) -> bool;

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

    fn set_vector_style_layers(&mut self, id: u32, layers: &str, lit: &[u8]) -> Result<(), String> {
        Engine::set_vector_style_layers(self, id, layers, lit)
    }

    fn camera_as_moved(&self) -> Camera {
        Engine::camera_as_moved(self)
    }

    fn set_vector_tile_loading(&mut self, id: u32, first_level: u8, deepest: u8, reach: f64) {
        Engine::set_vector_tile_loading(self, id, first_level, deepest, reach);
    }

    fn set_vector_tile_tasks(&mut self, id: u32, tasks: Box<dyn isard_system::Tasks>) {
        Engine::set_vector_tile_tasks(self, id, tasks);
    }

    fn set_vector_tile_style(&mut self, id: u32, layers: &str, source: (&str, u8), roofs: RoofMode) {
        Engine::set_vector_tile_style_natively(self, id, layers, source, roofs);
    }

    fn vector_tiles_loading(&self) -> bool {
        Engine::vector_tiles_loading(self)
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
