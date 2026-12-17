//! The JavaScript API of the network layers: the network added, its values, costs, scales, ramp and style, its counts

use super::NetworkLayer;
use crate::engine::Engine;
use isard_layers::networks::style::NetworkStyle;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** Pieces of a network layer: its edges cut along their lines, sorted by square; only the squares in view are drawn */
export interface NetworkStats {
  pieces: number;
  /** Drawn in the last frame */
  drawn: number;
}
";

#[wasm_bindgen]
impl Engine {
    /// Network of `mercator.length / 2` nodes (Mercator [0, 1], y towards the south, interleaved: converted by the
    /// JavaScript side, where `Math.tan` and `Math.log` are much faster than in WebAssembly) and `edges.length / 2`
    /// edges (node index pairs, interleaved). `line_start` and `line_points`: the line of each edge from A to B,
    /// points `line_start[e] .. line_start[e + 1]` of `line_points` (Mercator, interleaved; straight if fewer than
    /// two). `costs`: per edge, the cost of travelling it from A to B then from B to A; without, values are
    /// interpolated along the edges.
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `style` is not 25 numbers, `edges` is not node pairs or names a node past those of
    /// `mercator`, or the nodes or edges need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = addNetwork)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn add_network(
        &mut self,
        mercator: &[f64],
        edges: &[u32],
        line_start: Option<Box<[u32]>>,
        line_points: Option<Box<[f64]>>,
        costs: Option<Box<[f32]>>,
        style: &[f32],
    ) -> Result<u32, crate::host::Error> {
        let style = NetworkStyle::from_floats(style).ok_or("a network style is 25 numbers")?;
        let lines = line_start.as_deref().zip(line_points.as_deref());
        let layer = NetworkLayer::new(self, (mercator, edges), lines, costs.as_deref(), style)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// One value per node; negative = unreached
    #[wasm_bindgen(js_name = setNetworkValues)]
    pub fn set_network_values(&mut self, id: u32, values: &[f32]) {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<NetworkLayer>(id) {
            layer.set_values(&shared.memory, values);
        }
    }

    /// Costs of a network's edges (see `addNetwork`), when the way it is travelled changes; null: interpolated values
    #[wasm_bindgen(js_name = setNetworkCosts)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn set_network_costs(&mut self, id: u32, costs: Option<Box<[f32]>>) {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<NetworkLayer>(id) {
            layer.set_costs(&shared.memory, costs.as_deref());
        }
    }

    /// Style of a network: width (CSS pixels) and halo width as zoom stops (8 numbers each: four zooms, four values),
    /// then the maximum, the contour interval, the opacity, the halo opacity, the color of the unreached parts (RGBA
    /// 0-1) and the share of the maximum over which the colors fade out: 25 numbers
    #[wasm_bindgen(js_name = setNetworkStyle)]
    pub fn set_network_style(&mut self, id: u32, style: &[f32]) {
        if let (Some(layer), Some(style)) = (self.layer_mut::<NetworkLayer>(id), NetworkStyle::from_floats(style)) {
            layer.style = style;
        }
    }

    /// Width factor of each edge (1 without): rail lines wider than streets
    #[wasm_bindgen(js_name = setNetworkScales)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn set_network_scales(&mut self, id: u32, scales: Option<Box<[f32]>>) {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<NetworkLayer>(id) {
            layer.set_scales(&shared.memory, scales.as_deref());
        }
    }

    /// Colors of the values from 0 to the maximum, 256 RGBA texels (1024 bytes); undefined: green to red
    #[wasm_bindgen(js_name = setNetworkRamp)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn set_network_ramp(&mut self, id: u32, rgba: Option<Box<[u8]>>) {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<NetworkLayer>(id) {
            layer.set_ramp(&shared.memory, rgba.as_deref());
        }
    }
}

/// The web adapter's exports returning JavaScript values
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Pieces of a network in all and drawn in the last frame (only the squares in view are)
    #[wasm_bindgen(js_name = networkStats, unchecked_return_type = "NetworkStats | undefined")]
    #[must_use]
    pub fn network_stats(&self, id: u32) -> JsValue {
        self.layer::<NetworkLayer>(id).map_or(JsValue::UNDEFINED, |layer| {
            let (pieces, drawn) = layer.counts();

            crate::js::object(&[("pieces", (pieces as f64).into()), ("drawn", drawn.into())])
        })
    }
}
