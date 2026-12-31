//! The street wind layer on wgpu: its page API (`StreetWindLayer` of `generated/weather/street-wind.ts`, generated from
//! `isard_layers::fields::api`). The layer itself is `isard_layers::fields::street_wind`: a flow layer whose square of
//! streets follows the view (`follow`, in each frame before the flows step), solved by its task on the page's decoding
//! workers through the `Tasks` port (`setTasks`), its flows taken back in a frame after they arrived.

use crate::engine::Engine;
use isard_layers::fields::layer::{FlowLayer, PARTICLES, TRAIL};
use isard_layers::fields::street_wind::StreetWindLayer;
use isard_layers::fields::street_wind::Streets;
use isard_map::map::failures::LayerFailures;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// A street wind layer of `particles` particles (default `PARTICLES`) with trails of `trail` positions (default `TRAIL`),
    /// without streets yet (`setStreetWindStreets`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the trails need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = addStreetWind)]
    pub fn add_street_wind(
        &mut self,
        particles: Option<usize>,
        trail: Option<usize>,
    ) -> Result<u32, crate::host::Error> {
        let flow = FlowLayer::new(
            &*self.shared.memory,
            particles.unwrap_or(PARTICLES),
            trail.unwrap_or(TRAIL),
        )?;

        let failures = LayerFailures::new(
            self.map_view.failures.clone(),
            self.map_view.layered.map.layers.next_id(),
        );

        Ok(self.add_layer(Box::new(StreetWindLayer::new(flow, failures))))
    }

    /// A street wind layer's wind far away, `[u, v]` (m/s towards the east and the north): its flows mixed at once
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setStreetWind)]
    pub fn set_street_wind(&mut self, id: u32, wind: &JsValue) {
        let component = |i: u32| {
            js_sys::Reflect::get_u32(wind, i)
                .ok()
                .and_then(|x| x.as_f64())
                .unwrap_or(0.0)
        };

        if let Some(layer) = self.layer_mut::<StreetWindLayer>(id) {
            layer.set_wind(component(0), component(1));
            (self.map_view.redraw)();
        }
    }

    /// A street wind layer's streets: `{ style, layers, size, cell, iterations, minZoom }`, those not given at their
    /// defaults; its square solved again
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `streets` is not such an object
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setStreetWindStreets)]
    pub fn set_street_wind_streets(&mut self, id: u32, streets: &JsValue) -> Result<(), crate::host::Error> {
        self.street_wind_streets(id, Streets::from_json(&crate::js::json_of(streets))?);

        Ok(())
    }
}

impl Engine {
    /// Street wind layer `id`'s streets, its square solved again at the next frame
    fn street_wind_streets(&mut self, id: u32, streets: Streets) {
        let Some(layer) = self.map_view.layered.map.layers.by_id_mut(id) else {
            return;
        };
        let Some(layer) = layer.as_any_mut() else {
            return;
        };

        if let Some(layer) = layer.downcast_mut::<StreetWindLayer>() {
            layer.set_streets(streets, &mut self.map_view.layered.street_wind_tasks);
            (self.map_view.redraw)();
        }
    }
}
