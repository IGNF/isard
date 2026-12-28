//! The line layer on wgpu: its page API and its part of the frame. The layer itself, without a GPU, is `isard-layers`'
//! (`isard_layers::feature_layers::lines`), drawn from its lists by the renderer,
//! those into the ground's pages over the relief among them (`isard_graphic_engine::renderer::draping`).

use crate::engine::Engine;
use isard_layers::feature_layers::lines::LineLayer;
use isard_map::ground::AltitudeReference;
use wasm_bindgen::prelude::*;

/// Geometry of a line layer: polylines in Mercator, each with its feature
pub use isard_graphic_engine::scene::polylines::Polylines;

/// What the heights of lines are above, by its name (the ground without one)
fn altitude_reference(name: Option<String>) -> AltitudeReference {
    name.and_then(|name| AltitudeReference::named(&name))
        .unwrap_or_default()
}

/// `isard-layers`' line layer (which it derefs to)
#[wasm_bindgen]
impl Engine {
    /// Line layer of `feature_count` features: polylines given by their points (Mercator [0, 1], interleaved), the
    /// first point of each (`start`, one more entry than lines) and the feature each one belongs to
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the features or the lines need a table past the GPU's largest texture
    // `heights`: metres, one per point, the lines in space (above their `reference`: an `AltitudeReference`); none: draped
    #[wasm_bindgen(js_name = addLines)]
    pub fn add_lines(
        &mut self,
        points: &[f64],
        start: &[u32],
        feature: &[u32],
        feature_count: usize,
        heights: Option<Vec<f64>>,
        reference: Option<String>,
    ) -> Result<u32, crate::host::Error> {
        let geometry = Polylines { points, start, feature };
        let heights = heights.unwrap_or_default();
        let scene = LineLayer::new(
            &*self.shared.memory,
            &geometry,
            (&heights, altitude_reference(reference)),
            feature_count,
        )?;
        Ok(self.add_layer(Box::new(scene)))
    }

    /// New lines for a line layer (same arguments as `addLines`, the same features)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the lines need a table past the GPU's largest texture; the layer then keeps its
    /// lines
    #[wasm_bindgen(js_name = setLines)]
    pub fn set_lines(
        &mut self,
        id: u32,
        points: &[f64],
        start: &[u32],
        feature: &[u32],
        heights: Option<Vec<f64>>,
        reference: Option<String>,
    ) -> Result<(), crate::host::Error> {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<LineLayer>(id) {
            layer.set_geometry(
                &*shared.memory,
                &Polylines { points, start, feature },
                (&heights.unwrap_or_default(), altitude_reference(reference)),
            )?;
        }

        Ok(())
    }

    /// Dashes of a line layer, in line widths (`MapLibre`'s `line-dasharray`); 0, 0: solid
    #[wasm_bindgen(js_name = setLineDash)]
    pub fn set_line_dash(&mut self, id: u32, dash: f32, gap: f32) {
        if let Some(layer) = self.layer_mut::<LineLayer>(id) {
            layer.dash = [dash.max(0.0), gap.max(0.0), 0.0, 0.0];
        }
    }
}
