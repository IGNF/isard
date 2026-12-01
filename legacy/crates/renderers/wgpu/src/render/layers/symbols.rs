//! The symbol layer on wgpu: its page API, the engine's glyph and icon atlases (images of the GPU's memory, written by
//! regions), and the placement of its labels over the frame's relief. The layer itself, without a GPU, is the scene's
//! (`isard_scene::cartography::symbols`), drawn from its list by `render::draw` through the renderer's
//! `encode`.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use isard_core::cartography::symbols::{Scene, collision};
use isard_engine::layer::SceneLayer;
pub use isard_engine::symbols::{GlyphAtlas, IconAtlas};
use isard_graphic_engine::renderer::draw::DrawList;
pub use isard_scene::cartography::symbols::SymbolLayer as SceneSymbols;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

fn with_scene<T>(
    frame: &Frame,
    at: (&isard_core::view::camera::Camera, &isard_core::view::camera::View),
    place: impl FnOnce(&Scene) -> T,
) -> T {
    let relief = frame
        .relief
        .map(|(source, exaggeration)| (source as &dyn isard_core::draw::overlay::TilePool, exaggeration));

    isard_engine::symbols::with_scene(at, relief, place)
}

/// The scene's symbol layer (which it derefs to), its fading asking for frames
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

    fn place(&mut self, frame: &Frame, grid: &mut collision::Grid, full: bool) -> bool {
        let labels = &mut self.scene.labels;

        with_scene(frame, (frame.camera, frame.view), |scene| {
            labels.place(scene, grid, full)
        })
    }

    fn place_step(
        &mut self,
        frame: &Frame,
        at: (&isard_core::view::camera::Camera, &isard_core::view::camera::View),
        grid: &mut collision::Grid,
        stop: &mut dyn FnMut() -> bool,
    ) -> bool {
        let labels = &mut self.scene.labels;

        with_scene(frame, at, |scene| labels.place_step(scene, grid, stop))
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

        self.map
            .set_symbols(&shared.memory, id, (anchors, boxes, styles), (quads, paths))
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
        self.map
            .set_symbol_layer(id, (size, opacity), (min_zoom, max_zoom), (visible, occluded));
    }

    /// The glyph atlas shared by the symbol layers, one page: `width` × `height` bytes of signed distances
    /// (allocated again, filled with `data` if given)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) as `setGlyphPages` does
    #[wasm_bindgen(js_name = setGlyphAtlas)]
    pub fn set_glyph_atlas(
        &mut self,
        width: i32,
        height: i32,
        data: Option<Box<[u8]>>,
    ) -> Result<(), crate::host::Error> {
        self.set_glyph_pages(width, height, 1)?;
        if let Some(data) = data {
            self.update_glyph_page(0, 0, 0, width, height, &data);
        }

        Ok(())
    }

    /// The glyph atlas shared by the symbol layers, `pages` pages of `width` × `height` bytes of signed distances,
    /// allocated again and empty (`updateGlyphPage` fills them). A glyph on page `p` at row `v` has the atlas
    /// coordinate `v + p × height`
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `width` or `height` is not positive or past the GPU's largest texture, or `pages`
    /// is not 1 to 256
    #[wasm_bindgen(js_name = setGlyphPages)]
    pub fn set_glyph_pages(&mut self, width: i32, height: i32, pages: i32) -> Result<(), crate::host::Error> {
        let most = self.gpu.device.limits().max_texture_dimension_2d;
        let shared = self.shared.clone();

        self.map.set_glyph_pages(&shared.memory, (width, height, pages), most)
    }

    /// The icon atlas shared by the symbol layers: `width` × `height` RGBA texels, premultiplied, allocated again
    /// and empty (`updateIconAtlas` fills it)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `width` or `height` is not positive or past the GPU's largest texture
    #[wasm_bindgen(js_name = setIconAtlas)]
    pub fn set_icon_atlas(&mut self, width: i32, height: i32) -> Result<(), crate::host::Error> {
        let most = self.gpu.device.limits().max_texture_dimension_2d;
        let shared = self.shared.clone();

        self.map.set_icon_atlas(&shared.memory, (width, height), most)
    }

    /// A region of the icon atlas: `width` × `height` RGBA texels (premultiplied) at (`x`, `y`)
    #[wasm_bindgen(js_name = updateIconAtlas)]
    pub fn update_icon_atlas(&mut self, x: i32, y: i32, width: i32, height: i32, data: &[u8]) {
        self.map
            .update_icon_atlas(&self.shared.memory, (x, y, width, height), data);
    }

    /// A region of the first page of the glyph atlas: `width` × `height` bytes at (`x`, `y`)
    #[wasm_bindgen(js_name = updateGlyphAtlas)]
    pub fn update_glyph_atlas(&mut self, x: i32, y: i32, width: i32, height: i32, data: &[u8]) {
        self.update_glyph_page(0, x, y, width, height, data);
    }

    /// A region of a page of the glyph atlas: `width` × `height` bytes at (`x`, `y`) of the page
    #[wasm_bindgen(js_name = updateGlyphPage)]
    pub fn update_glyph_page(&mut self, page: i32, x: i32, y: i32, width: i32, height: i32, data: &[u8]) {
        self.map
            .update_glyph_page(&self.shared.memory, page, (x, y, width, height), data);
    }
}
