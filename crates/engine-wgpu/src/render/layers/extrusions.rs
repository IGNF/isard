//! The extrusion layer on wgpu: its page API and its part of the frame. The layer itself, without a GPU, is the scene's
//! (`isard_scene::extrusions`), drawn from its list by `render::draw` (its blocks' pipelines, `draw::blocks`).

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::draw::blocks;
use crate::render::layers::network::NetworkLayer;
use isard_core::city::extrusion;
use isard_core::draw::{DrawList, Pass};
use isard_core::mesh::shapes::Polygons;
use isard_core::view::anchor;
pub use isard_scene::extrusions::{BlockUniforms, ExtrusionLayer};
use wasm_bindgen::prelude::*;

impl Layer for ExtrusionLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        ExtrusionLayer::prepare(self, &frame.scene())
    }

    fn draws(&self) -> Option<(&DrawList, &dyn crate::render::draw::Resources)> {
        Some((self.list(), self))
    }

    fn forget(&mut self, id: u32) {
        self.forget_network(id);
    }

    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }

    fn solid(&self) -> bool {
        true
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
        // The blocks' pipelines made with the first layer drawing them
        blocks::Pipelines::of(&self.gpu.device, &self.shared);

        let layer = ExtrusionLayer::new(&self.shared.memory);

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Adds or replaces batch `key` of an extrusion layer: polygons as for `addFills`, `feature_count` features (the
    /// feature style gives each its height and base height as its two sizes, metres), each polygon's roof (`Roofs`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `feature_count` features need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = setExtrusionBatch)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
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
        roofs: &[u8],
        roof_heights: &[f32],
        metres: f64,
    ) -> Result<(), crate::host::Error> {
        let points = anchor::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        let roofs = extrusion::Roofs {
            shapes: roofs,
            heights: roof_heights,
            metres,
            ..extrusion::Roofs::default()
        };
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.set_batch(&shared.memory, key, (&polygons, feature, feature_count), roofs)?;
        }

        Ok(())
    }

    /// Whether the buildings of an extrusion layer, or of a vector tiles layer, show their windows on their walls
    #[wasm_bindgen(js_name = setFacades)]
    pub fn set_facades(&mut self, id: u32, on: bool) {
        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.facades = on;
        } else if let Some(layer) = self.layer_mut::<crate::render::layers::vectors::VectorLayer>(id) {
            layer.facades = on;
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
            layer.set_anchors(&shared.memory, key, anchors)?;
        }

        Ok(())
    }

    /// Removes batch `key` of an extrusion layer (nothing if there is none)
    #[wasm_bindgen(js_name = removeExtrusionBatch)]
    pub fn remove_extrusion_batch(&mut self, id: u32, key: u32) {
        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.remove_batch(key);
        }
    }
}
