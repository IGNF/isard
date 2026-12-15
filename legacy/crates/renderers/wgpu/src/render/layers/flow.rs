//! The flow layer on wgpu: its page API. The layer itself is `isard_layers::fields::flow` (its particles and trails in
//! `isard_graphic_engine`), drawn from its list by `render::draw` through the renderer's `encode`.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use isard_engine::layer::SceneLayer;
use isard_graphic_engine::renderer::draw::DrawList;
pub use isard_layers::fields::flow::FlowLayer as SceneFlow;
use wasm_bindgen::prelude::*;

/// The flow layer, drawn from its list
pub struct FlowLayer(SceneFlow);

impl std::ops::Deref for FlowLayer {
    type Target = SceneFlow;

    fn deref(&self) -> &SceneFlow {
        &self.0
    }
}

impl std::ops::DerefMut for FlowLayer {
    fn deref_mut(&mut self) -> &mut SceneFlow {
        &mut self.0
    }
}

isard_engine::delegate_state!(FlowLayer, 0);

impl Layer for FlowLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        SceneLayer::prepare(&mut self.0, &frame.scene())
    }

    fn draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some(SceneLayer::list(&self.0))
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some(SceneLayer::list(&self.0))
    }

    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        SceneLayer::stages(&self.0)
    }
}

#[wasm_bindgen]
impl Engine {
    /// A flow layer of `particles` particles (rounded up to a multiple of 4096) with trails of `trail` positions; its
    /// field comes with `setFlowField`
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the trails need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = addFlow)]
    pub fn add_flow(&mut self, particles: usize, trail: usize) -> Result<u32, crate::host::Error> {
        let layer = SceneFlow::new(&self.shared.memory, particles, trail)?;

        Ok(self.add_layer(Box::new(FlowLayer(layer))))
    }

    /// The field of a flow layer: `width` × `height` points over `bounds` (west, south, east, north, degrees: the
    /// longitudes and latitudes of the corner points; a last column one step short of 360° round the world), their
    /// east and north components (m/s, row after row from the north; not a number: none there). On the grid of the
    /// field before, the particles go on (its next field and blend kept); on another one, they start again
    #[wasm_bindgen(js_name = setFlowField)]
    pub fn set_flow_field(&mut self, id: u32, width: usize, height: usize, u: Vec<f32>, v: Vec<f32>, bounds: &[f64]) {
        if let Some(layer) = self.layer_mut::<FlowLayer>(id) {
            layer.trails.set_field((width, height), (u, v), bounds);
        }
    }

    /// A flow layer's second field, on its grid (the model's next hour, or the flow of a wind towards the north: east
    /// and north components, row after row; empty: none), mixed in by `setFlowBlend` or `setFlowWeights`
    #[wasm_bindgen(js_name = setFlowNext)]
    pub fn set_flow_next(&mut self, id: u32, u: Vec<f32>, v: Vec<f32>) {
        if let Some(layer) = self.layer_mut::<FlowLayer>(id) {
            layer.trails.flow.set_next(u, v);
        }
    }

    /// How far a flow layer's field has gone towards its next one, 0 to 1 (the time between the model's two hours)
    #[wasm_bindgen(js_name = setFlowBlend)]
    pub fn set_flow_blend(&mut self, id: u32, blend: f64) {
        if let Some(layer) = self.layer_mut::<FlowLayer>(id) {
            layer.trails.flow.set_blend(blend);
        }
    }

    /// A flow layer's velocity as `a` times its field plus `b` times its second one (a wind of `a` m/s towards the east
    /// and `b` towards the north, from the flows of 1 m/s each way): nothing sent again but two numbers
    #[wasm_bindgen(js_name = setFlowWeights)]
    pub fn set_flow_weights(&mut self, id: u32, a: f64, b: f64) {
        if let Some(layer) = self.layer_mut::<FlowLayer>(id) {
            layer.trails.flow.set_weights(a, b);
        }
    }

    /// A flow layer's second field becomes its field (the model's next hour reached): only the hour after it is then
    /// sent (`setFlowNext`)
    #[wasm_bindgen(js_name = promoteFlowNext)]
    pub fn promote_flow_next(&mut self, id: u32) {
        if let Some(layer) = self.layer_mut::<FlowLayer>(id) {
            layer.trails.flow.promote_next();
        }
    }

    /// The look of a flow layer's trails: speeds (m/s) and their colors (RGBA 0-1, four numbers each), up to 8;
    /// width (CSS pixels), opacity, height over the ground (metres), speed on screen (pixels a second for 10 m/s),
    /// particles moving for each 100 × 100 CSS pixels of the view (at most the layer's)
    #[wasm_bindgen(js_name = setFlowStyle)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_flow_style(
        &mut self,
        id: u32,
        speeds: &[f32],
        colors: &[f32],
        width: f32,
        opacity: f32,
        height: f32,
        speed: f64,
        density: f64,
    ) {
        if let Some(layer) = self.layer_mut::<FlowLayer>(id) {
            layer
                .trails
                .flow
                .set_style(speeds, colors, [width, opacity, height], speed, density);
        }
    }

    /// Moves a flow layer's particles by `seconds` of the page's time (one animation frame), in the current view;
    /// whether they moved (none in view, or no field: the map need not be drawn again)
    #[wasm_bindgen(js_name = stepFlow)]
    pub fn step_flow(&mut self, id: u32, seconds: f64) -> bool {
        let spawn = isard_layers::fields::flow::spawn(&self.map.nav.camera, self.view_bounds());
        let shared = self.shared.clone();

        self.layer_mut::<FlowLayer>(id)
            .is_some_and(|layer| layer.trails.step(&shared.memory, seconds, &spawn))
    }
}
