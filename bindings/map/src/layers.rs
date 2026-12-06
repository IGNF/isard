//! The map's layers in their drawing order (`isard_map::map::layers`), as the page keeps them across its engines: a
//! layer keeps its place and its rank while the engine drawing it is made again (after a GPU loss, or from the
//! placeholder the map starts on). The page tells the engine the order after each change (`Engine.setLayerOrder`)

use isard_map::map::layers::{Layer, Layers, Rank};
use wasm_bindgen::prelude::*;

/// A layer of the page's map: the page holds the layer itself, the map its place
struct Placed;

impl Layer for Placed {
    fn forget(&mut self, _id: u32) {}
}

/// The map's layers in their drawing order, each under the id it gets here (not the engine's, which changes with the
/// engine), the labels kept over the others
#[wasm_bindgen]
pub struct MapLayers(Layers<Placed>);

#[wasm_bindgen]
impl MapLayers {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self(Layers::default())
    }

    /// Adds a layer under the layers kept on top and the labels; its id
    pub fn add(&mut self) -> u32 {
        self.0.add(Placed)
    }

    /// Removes layer `id`
    pub fn remove(&mut self, id: u32) {
        self.0.remove(id);
    }

    /// Where layer `id` stays as others are added (`Rank::code`): 1 kept on top, under the application's labels (a
    /// basemap's labels), 2 one of the application's labels, over all, 0 under them
    #[wasm_bindgen(js_name = setRank)]
    pub fn set_rank(&mut self, id: u32, rank: u8) {
        self.0.set_rank(id, Rank::from_code(rank));
    }

    /// Moves layer `id` under layer `before`, or on top of all without it (over the labels too)
    #[wasm_bindgen(js_name = moveLayer)]
    pub fn move_layer(&mut self, id: u32, before: Option<u32>) {
        self.0.move_layer(id, before);
    }

    /// Moves layer `id` under all the others (a basemap, a hillshade)
    #[wasm_bindgen(js_name = moveToBottom)]
    pub fn move_to_bottom(&mut self, id: u32) {
        self.0.move_to_bottom(id);
    }

    /// The ids in drawing order, bottom first
    #[must_use]
    pub fn ids(&self) -> Vec<u32> {
        self.0.ids().collect()
    }
}

impl Default for MapLayers {
    fn default() -> Self {
        Self::new()
    }
}
