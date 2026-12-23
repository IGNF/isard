//! The street wind layer on wgpu: its page API (`StreetWindLayer` of `weather/street-wind.api.ts`, generated from
//! `isard_layers::fields::api`). The layer itself is `isard_layers::fields::street_wind`: a flow layer whose square of
//! streets follows the view (`follow`, in each frame before the flows step), solved by its task on the page's decoding
//! workers through the `Tasks` port (`setStreetWindTasks`), its flows taken back in a frame after they arrived.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use isard_graphic_engine::renderer::draw::{DrawList, Resources};
use isard_layers::fields::layer::FlowLayer;
use isard_layers::fields::street_wind::StreetWindLayer;
use isard_layers::fields::street_wind::Streets;
use isard_map::map::layer::Layer as MapLayer;
use wasm_bindgen::prelude::*;

impl Layer for StreetWindLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        MapLayer::update(self, &frame.scene(), &frame.loading())
    }

    fn draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        MapLayer::list(self)
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        MapLayer::list(self)
    }

    fn scene_stages(&self) -> Vec<(&DrawList, &dyn Resources)> {
        MapLayer::stages(self)
    }
}

#[wasm_bindgen]
impl Engine {
    /// A street wind layer of `particles` particles (default 16384) with trails of `trail` positions (default 24),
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
        let flow = FlowLayer::new(&self.shared.memory, particles.unwrap_or(16384), trail.unwrap_or(24))?;

        Ok(self.add_layer(Box::new(StreetWindLayer::new(flow))))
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
            (self.redraw)();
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
        let json = js_sys::JSON::stringify(streets).map_or_else(|_| "{}".into(), String::from);

        self.street_wind_streets(id, Streets::from_json(&json)?);

        Ok(())
    }

    /// Where the street wind layers' squares are solved: the page's decoding workers (or the page itself without them),
    /// through `host`
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setStreetWindTasks)]
    pub fn set_street_wind_tasks(&mut self, host: crate::render::layers::grids::FieldTaskHost) {
        self.map
            .street_wind_tasks
            .set_host(Box::new(crate::render::layers::grids::PageFieldTasks(host)));
    }

    /// Task `request` of a street wind layer finished (`FieldTaskHost.start`): its words
    /// (`fields::street_wind::to_words`), taken by its layer in the next frame
    #[wasm_bindgen(js_name = streetWindArrived)]
    pub fn street_wind_arrived(&mut self, request: u32, words: Box<[u64]>) {
        self.map.street_wind_tasks.arrived(request, Ok(words));
        (self.redraw)();
    }

    /// Task `request` of a street wind layer failed (`FieldTaskHost.start`): its square asked for again later
    #[wasm_bindgen(js_name = streetWindFailed)]
    pub fn street_wind_failed(&mut self, request: u32, error: String) {
        self.map.street_wind_tasks.arrived(request, Err(error));
        (self.redraw)();
    }
}

/// The street wind natively: its streets, its wind far away and the threads solving its squares, given by the
/// application
#[cfg(not(target_arch = "wasm32"))]
impl Engine {
    /// A street wind layer's streets (`Streets`): its square solved again
    pub fn set_street_wind_streets(&mut self, id: u32, streets: Streets) {
        self.street_wind_streets(id, streets);
    }

    /// A street wind layer's wind far away, `u` m/s towards the east and `v` towards the north: its flows mixed at once
    pub fn set_street_wind(&mut self, id: u32, [u, v]: [f64; 2]) {
        if let Some(layer) = self.layer_mut::<StreetWindLayer>(id) {
            layer.set_wind(u, v);
            (self.redraw)();
        }
    }

    /// Where the street wind layers' squares are solved from now on: threads running
    /// `isard_layers::fields::street_wind::download_and_solve` (the application's network)
    pub fn set_street_wind_tasks(&mut self, host: Box<dyn isard_system::Tasks>) {
        self.map.street_wind_tasks.set_host(host);
    }
}

impl Engine {
    /// Street wind layer `id`'s streets, its square solved again at the next frame
    fn street_wind_streets(&mut self, id: u32, streets: Streets) {
        let Some((_, isard_engine::map::Slot::Layer(layer))) = self.map.layers.iter_mut().find(|(i, _)| *i == id)
        else {
            return;
        };
        let layer: &mut dyn std::any::Any = layer.as_mut();

        if let Some(layer) = layer.downcast_mut::<StreetWindLayer>() {
            layer.set_streets(streets, &mut self.map.street_wind_tasks);
            (self.redraw)();
        }
    }
}
