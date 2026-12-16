//! What the application's layers (its vector layer, the labels) ask of the map, whatever draws it: wgpu's engine
//! (`isard_wgpu::Engine`, its methods as they are) or the map on Metal (`metal::Drawing`, through `isard-engine`'s API).
//! The same signatures as the engine's, so that the layers are written once. The vector tile layers are reached
//! through the map itself (`vector_tiles`: `isard_engine::vector_tiles::VectorTileMap`, one implementation); only
//! their layer is the host's to make (`add_vector_tiles`)

use isard_engine::vector_tiles::VectorTileMap;
use isard_graphic_engine::renderer::picking::Hit;
use isard_layers::city::models::Glow;
use isard_map::camera::Camera;
use isard_map::camera::Pose;
use isard_map::navigation::Movement;
use isard_system::Tasks;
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
    /// An empty layer of vector tiles, made as this backend draws it (`VectorTileMap::add_vector_tiles`); its id
    fn add_vector_tiles(&mut self) -> Result<u32, String>;

    /// The map's vector tile layers: their tasks, style, loading and picked features
    fn vector_tiles(&mut self) -> &mut impl VectorTileMap;

    /// The camera as set or moved
    fn camera_as_moved(&self) -> Camera;

    /// Asks what is under a screen point (CSS pixels), within `radius` CSS pixels: the request's number, its answer
    /// a frame or two later (`take_pick`)
    fn request_pick(&mut self, x: f64, y: f64, radius: f64) -> u32;

    /// The answer to picking request `id` once there (then forgotten)
    fn take_pick(&mut self, id: u32) -> Picked;

    /// An empty symbol layer; its id
    fn add_symbols(&mut self) -> Result<u32, String>;

    /// Keeps layer `id` over the layers added after it, under the application's labels (a basemap's labels,
    /// `isard_map::map::layers::Rank::KeptOnTop`), as the page does
    fn keep_layer_on_top(&mut self, id: u32);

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

    /// Moves the camera to `pose` as `movement` says: at once, an ease or a flight (`Engine::move_to`)
    fn move_to(&mut self, pose: Pose, movement: Movement);

    /// The Mercator position on the ground under a screen point (CSS pixels)
    fn ground_mercator(&self, x: f64, y: f64) -> Option<glam::DVec2>;

    /// Times the frames' parts on the GPU; whether the GPU can
    fn set_gpu_timing(&mut self, on: bool) -> bool;

    /// The last frame's GPU times (`Engine::gpu_timings`: its number, then three numbers a part); empty untimed
    fn gpu_timings(&self) -> Vec<f64>;

    /// What draws it, as the profile labels it
    fn backend(&self) -> String;

    /// A layer of the built-in model `name` (`placed::models::BuiltInModel::of`), without instances, its part from
    /// `glow.from` metres up lit at night; its id
    fn add_built_in_models(&mut self, name: &str, glow: Option<Glow>) -> u32;

    /// Things placed as `options` says into the model layers `models`, their tasks run by `host`
    /// (`isard_engine::map::Map::add_placed`)
    fn add_placed(&mut self, models: Vec<u32>, options: &str, host: Box<dyn Tasks>) -> Result<(), String>;
}

impl MapTarget for Engine {
    fn add_vector_tiles(&mut self) -> Result<u32, String> {
        Engine::add_vector_tiles(self)
    }

    fn vector_tiles(&mut self) -> &mut impl VectorTileMap {
        Engine::vector_tiles(self)
    }

    fn camera_as_moved(&self) -> Camera {
        Engine::camera_as_moved(self)
    }

    fn request_pick(&mut self, x: f64, y: f64, radius: f64) -> u32 {
        Engine::request_pick(self, x, y, Some(radius), None)
    }

    fn take_pick(&mut self, id: u32) -> Picked {
        Engine::take_pick(self, id).map_or(Picked::OnItsWay, |answer| Picked::Answered(answer.hit))
    }

    fn add_symbols(&mut self) -> Result<u32, String> {
        Engine::add_symbols(self)
    }

    fn keep_layer_on_top(&mut self, id: u32) {
        Engine::keep_layer_on_top(self, id);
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
        let [west, south, east, north] = self.view_bounds();

        Box::new([west.max(-180.0), south, east.min(180.0), north])
    }

    fn move_to(&mut self, pose: Pose, movement: Movement) {
        Engine::move_to(self, pose, movement);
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

    fn add_built_in_models(&mut self, name: &str, glow: Option<Glow>) -> u32 {
        let id = Engine::add_models(self, String::new(), None, None, Some(name.to_owned()), None);

        if let Some(Glow { from, color: [r, g, b] }) = glow {
            Engine::set_model_glow(self, id, from, r, g, b);
        }
        id
    }

    fn add_placed(&mut self, models: Vec<u32>, options: &str, host: Box<dyn Tasks>) -> Result<(), String> {
        Engine::add_placed(self, models, options, host)
    }
}
