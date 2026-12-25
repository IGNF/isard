//! The extrusion layer on wgpu: its page API and its part of the frame. The layer itself, without a GPU, is the scene's
//! (`isard_layers::city::extrusion`), drawn from its list by `render::draw` through the renderer's `encode`.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::layers::network::NetworkLayer;
use isard_graphic_engine::renderer::draw::DrawList;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_layers::city::extrusion;
pub use isard_layers::city::extrusion::ExtrusionLayer;
use isard_layers::city::roof_of_style;
use isard_map::map::layer::Layer as MapLayer;
use wasm_bindgen::prelude::*;

impl Layer for ExtrusionLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        MapLayer::update(self, &frame.scene(), &frame.loading())
    }

    fn draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        MapLayer::list(self)
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        MapLayer::list(self)
    }
}

#[wasm_bindgen]
impl Engine {
    /// An empty extrusion layer: its blocks come in batches (`setExtrusionBatch`)
    ///
    /// # Errors
    ///
    /// Never in practice: the layer starts empty
    #[wasm_bindgen(js_name = addExtrusions)]
    pub fn add_extrusions(&mut self) -> Result<u32, crate::host::Error> {
        let layer = ExtrusionLayer::new(&*self.shared.memory);

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Adds or replaces batch `key` of an extrusion layer: polygons as for `addFills`, `feature_count` features (the
    /// feature style gives each its height and base height as its two sizes, metres), each feature's roof as the style
    /// names it (`roof_of_style`; none: all flat) and its height over the walls (NaN: as its slopes make it)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `feature_count` features need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = setExtrusionBatch)]
    #[expect(
        clippy::too_many_arguments,
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API, a list of texts taken owned"
    )]
    pub fn set_extrusion_batch(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        feature: &[u32],
        feature_count: usize,
        roofs: Vec<String>,
        roof_heights: &[f32],
    ) -> Result<(), crate::host::Error> {
        // Other buildings: their style evaluated again for them (`styleFeatures`)
        self.feature_styles.remove(&(id, Some(key)));

        let points = isard_graphic_engine::scene::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        // Each polygon's roof, from its feature's
        let (shapes, heights): (Vec<u8>, Vec<f32>) = if roofs.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            let of_feature: Vec<u8> = roofs.iter().map(|r| roof_of_style(r)).collect();

            feature
                .iter()
                .map(|&f| {
                    let f = f as usize;

                    (
                        of_feature.get(f).copied().unwrap_or(0),
                        roof_heights.get(f).copied().unwrap_or(f32::NAN),
                    )
                })
                .unzip()
        };
        let roofs = extrusion::Roofs {
            shapes: &shapes,
            heights: &heights,
            metres: extrusion::metres_per_unit(&points),
            ..extrusion::Roofs::default()
        };
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.set_batch(&*shared.memory, key, (&polygons, feature, feature_count), roofs)?;
        }

        Ok(())
    }

    /// Whether the buildings of an extrusion layer, or of a vector tiles layer, show their windows on their walls
    #[wasm_bindgen(js_name = setFacades)]
    pub fn set_facades(&mut self, id: u32, on: bool) {
        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.facades = on;
        } else if let Some(layer) = self.layer_mut::<crate::render::layers::vectors::VectorLayer>(id) {
            layer.scene.facades = on;
        }
    }

    /// Colors an extrusion layer by the node values of network layer `network` (undefined: by its own values): each
    /// block takes min(value(A) + cost from A, value(B) + cost from B) from its anchors (`setExtrusionAnchors`),
    /// through the layer's ramp, up to `max` (above: its own color)
    #[wasm_bindgen(js_name = linkExtrusionNetwork)]
    pub fn link_extrusion_network(&mut self, id: u32, network: Option<u32>, max: f32) {
        let values = network.and_then(|n| self.layer::<NetworkLayer>(n).map(|l| (n, l.values().clone(), max)));

        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.link(values);
        }
    }

    /// Anchors of batch `key` on the linked network: per feature, node A, node B, cost from A, cost from B
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the batch's features need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = setExtrusionAnchors)]
    pub fn set_extrusion_anchors(&mut self, id: u32, key: u32, anchors: &[f32]) -> Result<(), crate::host::Error> {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.set_anchors(&*shared.memory, key, anchors)?;
        }

        Ok(())
    }

    /// Removes batch `key` of an extrusion layer (nothing if there is none)
    #[wasm_bindgen(js_name = removeExtrusionBatch)]
    pub fn remove_extrusion_batch(&mut self, id: u32, key: u32) {
        self.feature_styles.remove(&(id, Some(key)));
        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.remove_batch(key);
        }
    }
}
