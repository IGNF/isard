//! The map's time given to the layers that follow it, whichever their trade.

use crate::engine::Engine;
use isard_layers::city::models::layer::HeldModels;
use isard_layers::city::tiles3d::layer::Tiles3dLayer;
use isard_layers::fields::layer::FlowLayer;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// The map's time (ms since 1970): the instances of every model layer placed where their paths are then, a clip
    /// following the clock moved there; the flow layers that follow the clock shown at it; the tiles of 3D Tiles layers
    /// shown by their dates colored again where other features stand; kept for the layers added after. One call a
    /// change of the time for all of them
    #[wasm_bindgen(js_name = setMapTime)]
    pub fn set_map_time(&mut self, time: f64) {
        let mut changed = false;

        self.map_view.layered.map.time = time;
        for (_, slot) in self.map_view.layered.map.layers.iter_mut() {
            let Some(layer) = slot.as_any_mut() else {
                continue;
            };

            if let Some(models) = layer.downcast_mut::<HeldModels>() {
                changed |= models.models.place_at(time);
            } else if let Some(tiles) = layer.downcast_mut::<Tiles3dLayer>() {
                changed |= tiles.set_time(time);
            } else if let Some(flow) = layer.downcast_mut::<FlowLayer>() {
                flow.set_map_time(time);
            }
        }
        if changed {
            (self.map_view.redraw)();
        }
    }
}
