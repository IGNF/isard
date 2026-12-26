//! What the application's layers (its vector layer, the labels) ask of the map, whatever draws it: wgpu's engine
//! (`isard_bindings_engine::Engine`, its methods as they are) or the map on Metal (`metal::Drawing`, through the map's and the layers' API).
//! The same signatures as the engine's, so that the layers are written once. The vector tile layers are reached
//! through the map itself (`vector_tiles`: `isard_layers::vector_tiles::loading::VectorTileLoading`, one implementation); only
//! their layer is the host's to make (`add_vector_tiles`)

use isard_bindings_engine::Engine;
use isard_graphic_engine::renderer::picking::Hit;
use isard_graphic_engine::scene::polylines::Polylines;
use isard_layers::city::models::Glow;
use isard_layers::feature_layers::style::FeatureStyle;
use isard_layers::labels::features::{FeatureLabels, Labelling};
use isard_layers::labels::placement::SymbolStyle;
use isard_layers::maplibre_style::sprites::Sprites;
use isard_layers::vector_tiles::loading::VectorTileLoading;
use isard_map::camera::Camera;
use isard_map::camera::Pose;
use isard_map::map::layers::Layers;
use isard_map::navigation::Movement;
use isard_system::Tasks;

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
    /// What this backend holds a layer of its map as
    type Layer: isard_map::map::layer::Layer;

    /// An empty layer of vector tiles, made as this backend draws it and loaded by the map's `vector_tiles`; its id
    fn add_vector_tiles(&mut self) -> Result<u32, String>;

    /// The loading of the map's vector tile layers (their tasks, style, source) and the map's layers it reaches them
    /// in
    fn vector_tiles(&mut self) -> (&mut VectorTileLoading, &mut Layers<Self::Layer>);

    /// The images of the vector styles' sprites
    fn sprites(&mut self) -> &mut Sprites;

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
    /// and `images` the JSON texts the page gives `Engine::label_features`; or the glyph ranges their texts need and
    /// the map has not read (`add_glyph_range`, then again)
    fn label_features(&mut self, features: &str, images: &str) -> Result<Labelling, String>;

    /// A glyph range of a font (its first code point `start`) for the symbol layers' texts, the bytes of its file
    /// (`MapLibre`'s glyph protobuf), none for a range not found: its characters stay blank (`Engine::add_glyph_range`)
    fn add_glyph_range(&mut self, font: &str, start: u32, bytes: Option<&[u8]>);

    /// A line layer of `feature_count` features: polylines in Mercator, on the ground (`Engine::add_lines`); its id
    fn add_lines(&mut self, lines: &Polylines, feature_count: usize) -> Result<u32, String>;

    /// The dashes of line layer `id`, in line widths (`Engine::set_line_dash`)
    fn set_line_dash(&mut self, id: u32, dash: f32, gap: f32);

    /// A fill layer of `feature_count` features (`Engine::add_fills`): polygons by their points (Mercator,
    /// interleaved), the first point of each ring and the first ring of each polygon (one more entry each), the
    /// feature of each polygon; its id
    fn add_fills(
        &mut self,
        points: &[f64],
        starts: (&[u32], &[u32]),
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, String>;

    /// The style of the features of line or fill layer `id`, `kind` the layer's (`lines`, `fills`) and `style` the
    /// public API's as JSON (`Engine::style_features`)
    fn style_features(&mut self, id: u32, kind: &str, style: &str) -> Result<(), String>;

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
    /// (`isard_layers::layered_map::LayeredMap::add_placed`)
    fn add_placed(&mut self, models: Vec<u32>, options: &str, host: Box<dyn Tasks>) -> Result<(), String>;
}

/// Where the glyph ranges the labels' texts need are read: a font's name and a range's first code point, the bytes of
/// its file (none for a range not found)
pub type GlyphSource<'a> = &'a mut dyn FnMut(&str, u32) -> Option<Vec<u8>>;

/// The labels of a GeoJSON symbol layer's features (`MapTarget::label_features`), the glyph ranges their texts need
/// read from `glyphs` first, as the page fetches them (`Glyphs::load`): at most twice, a range not found not asked for
/// again
///
/// # Errors
///
/// When the JSON is malformed, or the ranges still missing after they were read
pub fn label_features(
    map: &mut impl MapTarget,
    (features, images): (&str, &str),
    glyphs: GlyphSource<'_>,
) -> Result<FeatureLabels, String> {
    for _ in 0..2 {
        match map.label_features(features, images)? {
            Labelling::Labelled(labels) => return Ok(labels),
            Labelling::GlyphsMissing(ranges) => {
                for (font, start) in ranges {
                    map.add_glyph_range(&font, start, glyphs(&font, start).as_deref());
                }
            }
        }
    }

    Err("labels: glyph ranges missing".to_owned())
}

impl MapTarget for Engine {
    type Layer = Box<dyn isard_map::map::layer::Layer>;

    fn add_vector_tiles(&mut self) -> Result<u32, String> {
        Engine::add_vector_tiles(self)
    }

    fn vector_tiles(&mut self) -> (&mut VectorTileLoading, &mut Layers<Self::Layer>) {
        Engine::vector_tiles(self)
    }

    fn sprites(&mut self) -> &mut Sprites {
        Engine::sprites(self)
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

    fn label_features(&mut self, features: &str, images: &str) -> Result<Labelling, String> {
        // The JSON is the application's own, well formed: the error (made for JavaScript) is never built natively
        let made = Engine::label_features(self, features, images).map_err(|_| "labels: JSON malformed")?;

        let missing = made.missing_fonts();

        if !missing.is_empty() {
            return Ok(Labelling::GlyphsMissing(
                missing.into_iter().zip(made.missing_starts()).collect(),
            ));
        }

        Ok(Labelling::Labelled(FeatureLabels {
            anchors: made.anchors().into_vec(),
            boxes: made.boxes().into_vec(),
            styles: made.styles().into_vec(),
            quads: made.quads().into_vec(),
            paths: made.paths().into_vec(),
        }))
    }

    fn add_glyph_range(&mut self, font: &str, start: u32, bytes: Option<&[u8]>) {
        Engine::add_glyph_range(self, font.to_owned(), start, bytes.map(<[u8]>::to_vec));
    }

    fn add_lines(&mut self, lines: &Polylines, feature_count: usize) -> Result<u32, String> {
        Engine::add_lines(
            self,
            lines.points,
            lines.start,
            lines.feature,
            feature_count,
            None,
            None,
        )
    }

    fn set_line_dash(&mut self, id: u32, dash: f32, gap: f32) {
        Engine::set_line_dash(self, id, dash, gap);
    }

    fn add_fills(
        &mut self,
        points: &[f64],
        (ring_start, polygon_start): (&[u32], &[u32]),
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, String> {
        Engine::add_fills(self, points, ring_start, polygon_start, feature, feature_count)
    }

    fn style_features(&mut self, id: u32, kind: &str, style: &str) -> Result<(), String> {
        // Read here first: the engine's error is made for JavaScript, never built natively
        FeatureStyle::parse(kind, style)?;
        Engine::style_features(self, id, kind, style, 0.0, None).map_err(|_| "a feature style not read".to_owned())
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
