//! The symbol layer on wgpu: its page API and the glyphs and icons it adds to the map's atlases (packed by the
//! renderer, `isard_graphic_engine::renderer::glyph_atlas`); its labels placed by the engine's
//! `isard_layers::labels::placing::Placement`. The layer itself, without a GPU, is the target's (`isard_layers::labels::layer`),
//! drawn from its list by `render::draw` through the renderer's `encode`.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use isard_engine::vector_tiles::VectorTileMap;
use isard_graphic_engine::renderer::draw::DrawList;
use isard_layers::labels::features::{Labelling, label_features};
use isard_layers::labels::glyphs;
pub use isard_layers::labels::layer::SymbolLayer as SceneSymbols;
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::sprites::{Sheet, Sprite};
use isard_map::map::layer::Layer as MapLayer;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// The target's symbol layer (which it derefs to), its fading asking for frames
pub struct SymbolLayer {
    scene: SceneSymbols,
    redraw: Rc<dyn Fn()>,
}

impl std::ops::Deref for SymbolLayer {
    type Target = SceneSymbols;

    fn deref(&self) -> &SceneSymbols {
        &self.scene
    }
}

impl std::ops::DerefMut for SymbolLayer {
    fn deref_mut(&mut self) -> &mut SceneSymbols {
        &mut self.scene
    }
}

isard_engine::delegate_state!(SymbolLayer, scene);

impl Layer for SymbolLayer {
    // Its labels fading: a frame asked for through the page
    fn prepare(&mut self, frame: &Frame) -> bool {
        if MapLayer::update(&mut self.scene, &frame.scene(), &frame.loading()) {
            (self.redraw)();
        }

        false
    }

    fn draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        MapLayer::list(&self.scene)
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        MapLayer::list(&self.scene)
    }

    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        MapLayer::stages(&self.scene)
    }
}

#[wasm_bindgen]
impl Engine {
    /// An empty symbol layer
    ///
    /// # Errors
    ///
    /// Never in practice: its tables start empty
    #[wasm_bindgen(js_name = addSymbols)]
    pub fn add_symbols(&mut self) -> Result<u32, crate::host::Error> {
        let layer = SymbolLayer {
            scene: SceneSymbols::new(&self.shared.memory)?,
            redraw: self.redraw.clone(),
        };

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Labels of a symbol layer, shaped by the page: anchors (Mercator, interleaved), their texts' boxes (min x, min y,
    /// max x, max y, CSS pixels from the anchor), styles (39 floats each, see `LABEL_FLOATS`), glyph and icon quads
    /// (11 floats each, see `QUAD_FLOATS`) and the lines their curved texts follow (`paths`: for each label, its number
    /// of points, the index of its anchor among them, then the points, Mercator; 0, 0 and none for the others)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the labels need a table past the GPU's largest texture; the layer then keeps its
    /// labels
    #[wasm_bindgen(js_name = setSymbols)]
    pub fn set_symbols(
        &mut self,
        id: u32,
        anchors: &[f64],
        boxes: &[f32],
        styles: &[f32],
        quads: &[f32],
        paths: &[f64],
    ) -> Result<(), crate::host::Error> {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<SymbolLayer>(id) {
            layer.set_labels(&shared.memory, (anchors, boxes, styles), quads, paths)?;
        }

        Ok(())
    }

    /// The labels of a GeoJSON symbol layer's features (`isard_layers::labels::features::label_features`): `features`
    /// the JSON list of each feature's label as the page evaluated its style, `images` the JSON index of the map's
    /// images their icons name (`x`, `y` their places in the icon atlas). Either the labels, as `setSymbols` takes them
    /// (their glyphs packed into the map's glyph atlas), or the glyph ranges their texts need first (`addGlyphRange`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `features` or `images` is not JSON
    #[wasm_bindgen(js_name = labelFeatures)]
    pub fn label_features(&mut self, features: &str, images: &str) -> Result<FeatureLabels, JsError> {
        let read =
            |json: &str| Json::parse(json).map_err(|e| JsError::new(&format!("labels: JSON malformed at {}", e.at)));
        let (features, images) = (read(features)?, read(images)?);
        let map = &mut self.map;

        Ok(FeatureLabels(label_features(
            &features,
            &images,
            &map.fonts,
            &mut map.map.atlases.glyphs,
        )))
    }

    /// A glyph range of a font (its first code point `start`) for the GeoJSON symbol layers' texts, the bytes of its
    /// file (`MapLibre`'s glyph protobuf), none for a range the page could not fetch (its characters stay blank)
    #[wasm_bindgen(js_name = addGlyphRange)]
    pub fn add_glyph_range(&mut self, font: String, start: u32, bytes: Option<Vec<u8>>) {
        // A malformed file counts as an empty one: its characters stay blank, it is not asked for again
        let read = bytes.map_or_else(Vec::new, |bytes| glyphs::read(&bytes).unwrap_or_default());

        self.map.fonts.add((font, start), read);
    }

    /// Layer-wide style of a symbol layer: size scale and opacity as zoom stops (four zooms then four values each),
    /// zoom range, visibility, hidden by the buildings
    #[wasm_bindgen(js_name = setSymbolLayer)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_symbol_layer(
        &mut self,
        id: u32,
        size: &[f32],
        opacity: &[f32],
        min_zoom: f64,
        max_zoom: f64,
        visible: bool,
        occluded: bool,
    ) {
        if let Some(layer) = self.layer_mut::<SymbolLayer>(id) {
            layer.set_style((size, opacity), (min_zoom, max_zoom), (visible, occluded));
        }
    }

    /// An icon of `width` × `height` RGBA pixels (not premultiplied), packed into the map's icon atlas
    /// (`IconAtlas::add`); its place, x then y, empty for an empty icon or once the atlas is full. The next frame
    /// writes it to the GPU's memory
    #[wasm_bindgen(js_name = addIcon)]
    pub fn add_icon(&mut self, width: u32, height: u32, rgba: &[u8]) -> Box<[u32]> {
        let place = self.map.map.atlases.icons.add((width, height), rgba);

        place.map_or_else(Box::default, |(x, y)| Box::from([x, y]))
    }

    /// A sprite of a vector basemap's style, as the page fetched it: its id in the style (`default` for a style's only
    /// sprite), its JSON `index` as text, and its sheet decoded to `width` × `height` RGBA pixels (not premultiplied).
    /// Its images join the map's under `prefix` then their names in the style, each cut into the icon atlas the first
    /// time a label or a pattern shows it (`VectorTileMap::add_sprite`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `index` is not JSON
    #[wasm_bindgen(js_name = addSprite)]
    pub fn add_sprite(
        &mut self,
        prefix: &str,
        id: String,
        index: &str,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<(), JsError> {
        let index =
            Json::parse(index).map_err(|e| JsError::new(&format!("sprite {id}: JSON malformed at {}", e.at)))?;
        let sheet = Sheet { width, height, rgba };

        self.map.add_sprite(prefix, Sprite { id, index, sheet });

        Ok(())
    }

    /// Forgets the sprites' images added under `prefix` (their basemap removed)
    #[wasm_bindgen(js_name = removeSprites)]
    pub fn remove_sprites(&mut self, prefix: &str) {
        self.map.sprites.remove(prefix);
    }

    /// Where a vector tile's patterns (`names`, the sprites' images added under `prefix`) are in the icon atlas, as
    /// `vectorTileArrived` and `setVectorTileStyles` take them: five numbers each, x, y, width, height (texels) and
    /// pixels per CSS pixel, zeros for an image the atlas does not have
    #[wasm_bindgen(js_name = patternPlaces)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "wasm-bindgen gives a list of strings by value"
    )]
    pub fn pattern_places(&mut self, prefix: &str, names: Vec<String>) -> Box<[f32]> {
        self.map
            .sprites
            .pattern_places(prefix, &names, &mut self.map.map.atlases.icons)
            .into_boxed_slice()
    }

    /// The map's glyph and icon atlases, taken for the engine made in this one's place (after a GPU loss): the places
    /// given so far stay valid there (`adoptAtlases`), and its vector tiles' labels placed in them and its sprites'
    /// images go with them; this engine's atlases start again empty
    #[wasm_bindgen(js_name = takeAtlases)]
    pub fn take_atlases(&mut self) -> LabelAtlases {
        LabelAtlases(
            std::mem::take(&mut self.map.map.atlases),
            std::mem::take(&mut self.map.fonts),
            self.map.take_tile_labels(),
            std::mem::take(&mut self.map.sprites),
        )
    }

    /// The atlases of the engine this one replaces (`takeAtlases`), written to this engine's GPU memory by the next
    /// frame
    #[wasm_bindgen(js_name = adoptAtlases)]
    pub fn adopt_atlases(&mut self, atlases: LabelAtlases) {
        self.map.map.atlases = atlases.0.for_new_device();
        self.map.fonts = atlases.1;
        self.map.moved_labels = atlases.2;
        self.map.sprites = atlases.3;
    }
}

impl Engine {
    /// Glyph bitmaps for the labels, packed into the map's glyph atlas (`Atlases::add_glyphs`): `glyphs` gives for each
    /// its font's number in `fonts`, its code point, its bitmap's width and height (its buffer included), `bitmaps`
    /// them one after the other. The place of each in the atlas, x then y (-1, -1 for a glyph without ink or once the
    /// atlas is full); a glyph's place stays valid as the atlas grows, and on an engine that took this one's atlases.
    /// The next frame writes them to the GPU's memory. Not exported to the page, whose labels come shaped from the
    /// engine's glyph ranges: the native picture test `symbols` fills the atlas this way, without a glyph file
    pub fn add_glyphs(&mut self, fonts: &[String], glyphs: &[u32], bitmaps: &[u8]) -> Vec<i32> {
        self.map.map.atlases.add_glyphs(fonts, glyphs, bitmaps)
    }
}

/// A map's glyph and icon atlases moving from one engine to the next (`takeAtlases`, `adoptAtlases`), with the glyph
/// ranges read for its GeoJSON labels, its vector tiles' labels, whose quads point into them (by the labels' style:
/// the layer of the same labels takes them there), and its sprites' images, which keep their places there
#[wasm_bindgen]
pub struct LabelAtlases(
    isard_graphic_engine::renderer::glyph_atlas::Atlases,
    isard_layers::labels::tile::Fonts,
    Vec<(String, isard_layers::labels::layer::TiledLabels)>,
    isard_layers::maplibre_style::sprites::Sprites,
);

/// What `labelFeatures` gives: a GeoJSON symbol layer's labels, or the glyph ranges they need first
#[wasm_bindgen]
pub struct FeatureLabels(Labelling);

#[wasm_bindgen]
impl FeatureLabels {
    /// The labels, None while glyph ranges are missing (`missingFonts`, `missingStarts`)
    fn labels(&self) -> Option<&isard_layers::labels::features::FeatureLabels> {
        match &self.0 {
            Labelling::Labelled(labels) => Some(labels),
            Labelling::GlyphsMissing(_) => None,
        }
    }

    fn missing(&self) -> &[isard_layers::labels::tile::GlyphRange] {
        match &self.0 {
            Labelling::Labelled(_) => &[],
            Labelling::GlyphsMissing(ranges) => ranges,
        }
    }

    /// The font of each glyph range missing
    #[wasm_bindgen(js_name = missingFonts)]
    #[must_use]
    pub fn missing_fonts(&self) -> Vec<String> {
        self.missing().iter().map(|(font, _)| font.clone()).collect()
    }

    /// The first code point of each glyph range missing
    #[wasm_bindgen(js_name = missingStarts)]
    #[must_use]
    pub fn missing_starts(&self) -> Box<[u32]> {
        self.missing().iter().map(|&(_, start)| start).collect()
    }

    /// Their anchors (Mercator, interleaved)
    #[must_use]
    pub fn anchors(&self) -> Box<[f64]> {
        self.labels().map_or_else(Box::default, |l| l.anchors.as_slice().into())
    }

    /// Their texts' collision boxes
    #[must_use]
    pub fn boxes(&self) -> Box<[f32]> {
        self.labels().map_or_else(Box::default, |l| l.boxes.as_slice().into())
    }

    /// Their styles (`LABEL_FLOATS` each)
    #[must_use]
    pub fn styles(&self) -> Box<[f32]> {
        self.labels().map_or_else(Box::default, |l| l.styles.as_slice().into())
    }

    /// Their quads (`QUAD_FLOATS` each)
    #[must_use]
    pub fn quads(&self) -> Box<[f32]> {
        self.labels().map_or_else(Box::default, |l| l.quads.as_slice().into())
    }

    /// The lines their curved texts follow
    #[must_use]
    pub fn paths(&self) -> Box<[f64]> {
        self.labels().map_or_else(Box::default, |l| l.paths.as_slice().into())
    }
}
