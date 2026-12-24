//! What the application's layers (its vector layer, the labels) ask of the map, whatever draws it: wgpu's engine
//! (`isard_wgpu::Engine`, its methods as they are) or the map on Metal (`metal::Drawing`, through `isard-engine`'s API).
//! The same signatures as the engine's, so that the layers are written once. The vector tile layers are reached
//! through the map itself (`vector_tiles`: `isard_engine::vector_tiles::VectorTileMap`, one implementation); only
//! their layer is the host's to make (`add_vector_tiles`)

use isard_engine::vector_tiles::VectorTileMap;
use isard_graphic_engine::renderer::picking::Hit;
use isard_layers::city::models::Glow;
use isard_layers::labels::features::FeatureLabels;
use isard_layers::labels::placement::SymbolStyle;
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

    /// Device pixels per CSS pixel of what the map is drawn into
    fn pixel_ratio(&self) -> f64;

    /// An empty symbol layer; its id
    fn add_symbols(&mut self) -> Result<u32, String>;

    /// An icon of `width` × `height` RGBA pixels (not premultiplied) packed into the map's icon atlas
    /// (`Engine::add_icon`, the page's `map.addImage`); its place, none once the atlas is full
    fn add_icon(&mut self, width: u32, height: u32, rgba: &[u8]) -> Option<(u32, u32)>;

    /// The labels of a GeoJSON symbol layer's features (`isard_layers::labels::features::label_features`), `features`
    /// and `images` the JSON texts the page gives `Engine::label_features`; an error while their texts need glyph
    /// ranges the map has not read
    fn label_features(&mut self, features: &str, images: &str) -> Result<FeatureLabels, String>;

    /// The labels of symbol layer `id` (`Engine::set_symbols`)
    fn set_symbols(&mut self, id: u32, labels: &FeatureLabels) -> Result<(), String>;

    /// Keeps layer `id` over the layers added after it, under the application's labels (a basemap's labels,
    /// `isard_map::map::layers::Rank::KeptOnTop`), as the page does
    fn keep_layer_on_top(&mut self, id: u32);

    /// The style of symbol layer `id` (`Engine::set_symbol_layer`, the page's `SymbolLayer.setStyle`)
    fn set_symbol_style(&mut self, id: u32, style: &SymbolStyle);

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

    fn pixel_ratio(&self) -> f64 {
        Engine::pixel_ratio(self)
    }

    fn add_symbols(&mut self) -> Result<u32, String> {
        Engine::add_symbols(self)
    }

    fn add_icon(&mut self, width: u32, height: u32, rgba: &[u8]) -> Option<(u32, u32)> {
        match *Engine::add_icon(self, width, height, rgba) {
            [x, y] => Some((x, y)),
            _ => None,
        }
    }

    fn label_features(&mut self, features: &str, images: &str) -> Result<FeatureLabels, String> {
        // The JSON is the application's own, well formed: the error (made for JavaScript) is never built natively
        let made = Engine::label_features(self, features, images).map_err(|_| "labels: JSON malformed")?;

        if !made.missing_fonts().is_empty() {
            return Err("labels: glyph ranges missing".to_owned());
        }

        Ok(FeatureLabels {
            anchors: made.anchors().into_vec(),
            boxes: made.boxes().into_vec(),
            styles: made.styles().into_vec(),
            quads: made.quads().into_vec(),
            paths: made.paths().into_vec(),
        })
    }

    fn set_symbols(&mut self, id: u32, labels: &FeatureLabels) -> Result<(), String> {
        Engine::set_symbols(
            self,
            id,
            &labels.anchors,
            &labels.boxes,
            &labels.styles,
            &labels.quads,
            &labels.paths,
        )
    }

    fn keep_layer_on_top(&mut self, id: u32) {
        Engine::keep_layer_on_top(self, id);
    }

    fn set_symbol_style(&mut self, id: u32, style: &SymbolStyle) {
        Engine::set_symbol_layer(
            self,
            id,
            style.size.as_flattened(),
            style.opacity.as_flattened(),
            style.min_zoom,
            style.max_zoom,
            style.visible,
            style.occluded,
        );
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
