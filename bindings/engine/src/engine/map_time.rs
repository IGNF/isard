//! The map's time given to the layers that follow it, whichever their trade (`LayeredMap::set_time`).

use crate::engine::Engine;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// The map's time (ms since 1970): the instances of every model layer placed where their paths are then, a clip
    /// following the clock moved there; the flow layers that follow the clock shown at it; the tiles of 3D Tiles layers
    /// shown by their dates colored again where other features stand; kept for the layers added after. One call a
    /// change of the time for all of them
    #[wasm_bindgen(js_name = setMapTime)]
    pub fn set_map_time(&mut self, time: f64) {
        if self.map_view.layered.set_time(time) {
            (self.map_view.redraw)();
        }
    }
}
