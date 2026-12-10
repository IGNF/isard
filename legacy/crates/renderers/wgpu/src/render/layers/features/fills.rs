//! The fill layer on wgpu: its page API and its part of the frame. The layer itself, without a GPU, is the target's
//! (`isard_layers::feature_layers::fills`), drawn from its list by `render::draw` through the renderer's `encode`.

use crate::engine::Engine;
use crate::layer::{Encode, Frame, Layer};
use isard_engine::layer::SceneLayer;
use isard_graphic_engine::renderer::draw::{DrawList, Pass};
use isard_graphic_engine::scene::shapes::Polygons;
pub use isard_layers::feature_layers::fills::FillLayer as SceneFills;
use wasm_bindgen::prelude::*;

/// The scene's fill layer (which it derefs to)
pub struct FillLayer {
    scene: SceneFills,
}

impl std::ops::Deref for FillLayer {
    type Target = SceneFills;

    fn deref(&self) -> &SceneFills {
        &self.scene
    }
}

impl std::ops::DerefMut for FillLayer {
    fn deref_mut(&mut self) -> &mut SceneFills {
        &mut self.scene
    }
}

isard_engine::delegate_state!(FillLayer, scene);

impl Layer for FillLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        SceneLayer::prepare(&mut self.scene, &frame.scene())
    }

    fn draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some((SceneLayer::list(&self.scene).0, &self.scene))
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some(SceneLayer::list(&self.scene))
    }

    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        SceneLayer::stages(&self.scene)
    }

    /// Flat, or over the relief each pixel's feature: a shadow volume from the clear stencil the picking pass starts
    /// with, left clear
    fn encode_ids(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        pass.set_stencil_reference(0);
        self.encode_in(pass, Pass::Pick, encode);
    }
}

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
        let scene = SceneFills::new(&self.shared.memory, &polygons, feature, feature_count)?;
        let layer = FillLayer { scene };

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

            layer.set_geometry(&shared.memory, &polygons, feature);
        }
    }
}
