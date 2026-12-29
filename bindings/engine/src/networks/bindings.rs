//! The JavaScript API of the network layers: the network added, its values, costs, scales and style, its counts

use super::NetworkLayer;
use crate::engine::Engine;
use isard_layers::networks::style::NetworkStyle;
use isard_layers::networks::{check, points_from};
use wasm_bindgen::prelude::*;

/// An error of a network's arrays, as the page reads it
fn refused(error: &str) -> JsError {
    JsError::new(&format!("isard: {error}"))
}

/// Throws unless `edges` are pairs of the nodes given by `numbers` numbers (`networks::check`): asked before the layer
/// is made, which waits for an engine while the GPU is lost
///
/// # Errors
///
/// When a count is odd, an edge names a node past the last or the lines are not one an edge
#[wasm_bindgen(js_name = checkNetwork)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "a wasm-bindgen export: JavaScript hands its values over"
)]
pub fn check_network(
    numbers: usize,
    edges: &[u32],
    line_start: Option<Box<[u32]>>,
    line_numbers: Option<usize>,
) -> Result<(), JsError> {
    check(numbers, edges, line_start.as_deref().zip(line_numbers)).map_err(|error| refused(&error))
}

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
    /// Network of `nodes.length / 2` nodes and `edges.length / 2` edges (node index pairs, interleaved), drawn by the
    /// default style until `setNetworkStyle`. `nodes`: their positions in Mercator [0, 1], y towards the south,
    /// interleaved, as 32-bit offsets from `origin` (two numbers): projected by the page, where `Math.tan` and
    /// `Math.log` are much faster than in WebAssembly, and half the bytes to hand over. `line_start` and
    /// `line_points`: the line of each edge from A to B, points `line_start[e] .. line_start[e + 1]` of `line_points`
    /// (offsets from `origin` as the nodes; straight if fewer than two).
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `origin` is not two numbers, `edges` is not node pairs or names a node past those
    /// of `nodes`, or the nodes or edges need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = addNetwork)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn add_network(
        &mut self,
        origin: &[f64],
        nodes: &[f32],
        edges: &[u32],
        line_start: Option<Box<[u32]>>,
        line_points: Option<Box<[f32]>>,
    ) -> Result<u32, JsError> {
        let &[x, y] = origin else {
            return Err(JsError::new("isard: a network's origin is two numbers"));
        };

        // The count of the nodes only, before their points are made, which leave an odd number out: the layer checks
        // the edges
        check(nodes.len(), &[], None).map_err(|error| refused(&error))?;

        let origin = glam::DVec2::new(x, y);
        let mercator = points_from(origin, nodes);
        let line_points = line_points.map(|offsets| points_from(origin, &offsets));
        let lines = line_start.as_deref().zip(line_points.as_deref());

        self.add_network_at(&mercator, edges, lines)
            .map_err(|error| refused(&error))
    }

    /// One value per node; negative = unreached. Undefined: every node unreached
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when they are not one a node
    #[wasm_bindgen(js_name = setNetworkValues)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn set_network_values(&mut self, id: u32, values: Option<Box<[f32]>>) -> Result<(), JsError> {
        let shared = self.shared.clone();

        self.layer_mut::<NetworkLayer>(id)
            .map_or(Ok(()), |layer| layer.set_values(&*shared.memory, values.as_deref()))
            .map_err(|error| refused(&error))
    }

    /// Costs of a network's edges: per edge, the cost of travelling it from A to B then from B to A, when the way it
    /// is travelled changes; undefined: values interpolated along the edges
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when they are not two an edge
    #[wasm_bindgen(js_name = setNetworkCosts)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn set_network_costs(&mut self, id: u32, costs: Option<Box<[f32]>>) -> Result<(), JsError> {
        let shared = self.shared.clone();

        self.layer_mut::<NetworkLayer>(id)
            .map_or(Ok(()), |layer| layer.set_costs(&*shared.memory, costs.as_deref()))
            .map_err(|error| refused(&error))
    }

    /// Width factor of each edge (1 without): rail lines wider than streets
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when they are not one an edge
    #[wasm_bindgen(js_name = setNetworkScales)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn set_network_scales(&mut self, id: u32, scales: Option<Box<[f32]>>) -> Result<(), JsError> {
        let shared = self.shared.clone();

        self.layer_mut::<NetworkLayer>(id)
            .map_or(Ok(()), |layer| layer.set_scales(&*shared.memory, scales.as_deref()))
            .map_err(|error| refused(&error))
    }
}

/// What a native application calls with its own values, and the exports above with the page's
impl Engine {
    /// Network of nodes at `mercator` (Mercator [0, 1], y towards the south, interleaved) and `edges` (node index
    /// pairs), `lines` the line of each edge (`NetworkLayer::new`), drawn by the default style until `style_network`
    ///
    /// # Errors
    ///
    /// When the edges are not node pairs or name a node past the last, or the nodes or edges need a table past the
    /// GPU's largest texture
    pub fn add_network_at(
        &mut self,
        mercator: &[f64],
        edges: &[u32],
        lines: Option<(&[u32], &[f64])>,
    ) -> Result<u32, String> {
        let layer = NetworkLayer::new(&*self.shared.memory, mercator, edges, lines)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Style of a network, its ramp with it
    pub fn style_network(&mut self, id: u32, style: &NetworkStyle) {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<NetworkLayer>(id) {
            layer.set_style(&*shared.memory, style);
        }
    }
}

/// The web adapter's exports returning JavaScript values
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Style of a network, from the page's object (`NetworkStyle`: its fields left out at their defaults), its ramp
    /// with it
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the object is not a network's style (a field of another type)
    #[wasm_bindgen(js_name = setNetworkStyle)]
    pub fn set_network_style(&mut self, id: u32, style: &JsValue) -> Result<(), crate::host::Error> {
        let json = js_sys::JSON::stringify(style).map_or_else(|_| "{}".to_owned(), String::from);
        self.style_network(id, &NetworkStyle::from_json(&json)?);

        Ok(())
    }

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
