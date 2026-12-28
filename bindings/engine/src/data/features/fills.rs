//! The fill layer on wgpu: its page API and its part of the frame. The layer itself, without a GPU, is `isard-layers`'
//! (`isard_layers::feature_layers::fills`), drawn from its list by the renderer.

use crate::engine::Engine;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_layers::feature_layers::fills::FillLayer;
use wasm_bindgen::prelude::*;

/// The scene's fill layer (which it derefs to)
#[wasm_bindgen]
impl Engine {
    /// Fill layer of `feature_count` features: polygons given by their points (Mercator [0, 1], interleaved), the first
    /// point of each ring (`ring_start`, one more entry than rings), the first ring of each polygon (`polygon_start`,
    /// one more entry than polygons; the first ring is the outer one, the others holes) and the feature of each polygon
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `feature_count` features need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = addFills)]
    pub fn add_fills(
        &mut self,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, crate::host::Error> {
        let points = isard_graphic_engine::scene::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        let scene = FillLayer::new(&*self.shared.memory, &polygons, feature, feature_count)?;
        let layer = scene;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// New polygons for a fill layer (same arguments as `addFills`, the same features)
    #[wasm_bindgen(js_name = setFills)]
    pub fn set_fills(&mut self, id: u32, points: &[f64], ring_start: &[u32], polygon_start: &[u32], feature: &[u32]) {
        let points = isard_graphic_engine::scene::points(points);
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<FillLayer>(id) {
            let polygons = Polygons {
                points: &points,
                ring_start,
                polygon_start,
            };

            layer.set_geometry(&*shared.memory, &polygons, feature);
        }
    }
}
