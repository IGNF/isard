//! The symbol layer on wgpu: its page API and the glyphs and icons it adds to the map's atlases (packed by the
//! renderer, `isard_graphic_engine::renderer::glyph_atlas`); its labels placed by the engine's
//! `isard_engine::symbols::Placement`. The layer itself, without a GPU, is the target's (`isard_layers::labels::layer`),
//! drawn from its list by `render::draw` through the renderer's `encode`.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use isard_engine::layer::SceneLayer;
use isard_graphic_engine::renderer::draw::DrawList;
pub use isard_layers::labels::layer::SymbolLayer as SceneSymbols;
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
        if SceneLayer::prepare(&mut self.scene, &frame.scene()) {
            (self.redraw)();
        }

        false
    }

    fn draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some((SceneLayer::list(&self.scene).0, &self.scene))
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some(SceneLayer::list(&self.scene))
    }

    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        SceneLayer::stages(&self.scene)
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

    /// Glyph bitmaps for the labels, packed into the map's glyph atlas (`Map::add_glyphs`): `glyphs` gives for each
    /// its font's number in `fonts`, its code point, its bitmap's width and height (its buffer included), `bitmaps`
    /// them one after the other. The place of each in the atlas, x then y (-1, -1 for a glyph without ink or once the
    /// atlas is full); a glyph's place stays valid as the atlas grows, and on an engine that took this one's atlases.
    /// The next frame writes them to the GPU's memory
    #[wasm_bindgen(js_name = addGlyphs)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "wasm-bindgen gives a list of strings by value"
    )]
    pub fn add_glyphs(&mut self, fonts: Vec<String>, glyphs: &[u32], bitmaps: &[u8]) -> Box<[i32]> {
        self.map.add_glyphs(&fonts, glyphs, bitmaps).into_boxed_slice()
    }

    /// A vector tile's labels' quads moved to their places in the map's atlases
    /// (`isard_layers::labels::tile::in_atlases`): the tile's glyphs (`fonts`, `glyphs`: font number, code point,
    /// width, height each; `bitmaps`) packed into the glyph atlas, the quads naming them moved to their places, those
    /// of its icons to their images' (`icons`: x, y of each of the tile's images in the icon atlas, -1, -1 for one not
    /// there; `labelIcons`: each label's image among them). Always true (the stand-in engine after a GPU loss answers
    /// undefined)
    #[wasm_bindgen(js_name = placeTileLabels)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "wasm-bindgen gives a list of strings by value"
    )]
    pub fn place_tile_labels(
        &mut self,
        quads: &mut [f32],
        fonts: Vec<String>,
        glyphs: &[u32],
        bitmaps: &[u8],
        label_icons: &[i32],
        icons: &[i32],
    ) -> bool {
        isard_layers::labels::tile::in_atlases(
            quads,
            (&fonts, glyphs, bitmaps),
            (label_icons, icons),
            &mut self.map.atlases.glyphs,
        );

        true
    }

    /// An icon of `width` × `height` RGBA pixels (not premultiplied), packed into the map's icon atlas
    /// (`Map::add_icon`); its place, x then y, empty for an empty icon or once the atlas is full. The next frame
    /// writes it to the GPU's memory
    #[wasm_bindgen(js_name = addIcon)]
    pub fn add_icon(&mut self, width: u32, height: u32, rgba: &[u8]) -> Box<[u32]> {
        let place = self.map.add_icon((width, height), rgba);

        place.map_or_else(Box::default, |(x, y)| Box::from([x, y]))
    }

    /// The map's glyph and icon atlases, taken for the engine made in this one's place (after a GPU loss): the places
    /// given so far stay valid there (`adoptAtlases`); this engine's atlases start again empty
    #[wasm_bindgen(js_name = takeAtlases)]
    pub fn take_atlases(&mut self) -> LabelAtlases {
        LabelAtlases(std::mem::take(&mut self.map.atlases))
    }

    /// The atlases of the engine this one replaces (`takeAtlases`), written to this engine's GPU memory by the next
    /// frame
    #[wasm_bindgen(js_name = adoptAtlases)]
    pub fn adopt_atlases(&mut self, atlases: LabelAtlases) {
        self.map.atlases = atlases.0.for_new_device();
    }
}

/// A map's glyph and icon atlases moving from one engine to the next (`takeAtlases`, `adoptAtlases`)
#[wasm_bindgen]
pub struct LabelAtlases(isard_graphic_engine::renderer::glyph_atlas::Atlases);
