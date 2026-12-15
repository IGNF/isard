//! The volume layer on wgpu: its page API. The layer itself, without a GPU, is the scene's
//! (`isard_layers::city::volumes`), drawn from its list by `render::draw` through the renderer's `encode`.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use isard_engine::layer::SceneLayer;
use isard_graphic_engine::renderer::draw::DrawList;
use isard_graphic_engine::scene::shapes::Polygons;
pub use isard_layers::city::volumes::VolumeLayer as SceneVolumes;
use wasm_bindgen::prelude::*;

/// The scene's volume layer, drawn from its list
pub struct VolumeLayer(SceneVolumes);

impl std::ops::Deref for VolumeLayer {
    type Target = SceneVolumes;

    fn deref(&self) -> &SceneVolumes {
        &self.0
    }
}

impl std::ops::DerefMut for VolumeLayer {
    fn deref_mut(&mut self) -> &mut SceneVolumes {
        &mut self.0
    }
}

isard_engine::delegate_state!(VolumeLayer, 0);

impl Layer for VolumeLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        SceneLayer::prepare(&mut self.0, &frame.scene())
    }

    fn draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some((SceneLayer::list(&self.0).0, &self.0))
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
    // Volume layer of `feature_count` features: polygons given as `addFills` takes them (Mercator [0, 1],
    // interleaved), each between its feature's floor and ceiling (`setVolumeHeights`). Throws (to JavaScript) when the
    // features need a table past the GPU's largest texture. (`//`: the `///` comments are copied into the bindings)
    /// Volume layer
    ///
    /// # Errors
    ///
    /// A table too large
    #[wasm_bindgen(js_name = addVolumes)]
    pub fn add_volumes(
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
        let layer = SceneVolumes::new(&self.shared.memory, &polygons, feature, feature_count)?;

        Ok(self.add_layer(Box::new(VolumeLayer(layer))))
    }

    /// New polygons of a volume layer
    #[wasm_bindgen(js_name = setVolumes)]
    pub fn set_volumes(&mut self, id: u32, points: &[f64], ring_start: &[u32], polygon_start: &[u32], feature: &[u32]) {
        let points = isard_graphic_engine::scene::points(points);
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<VolumeLayer>(id) {
            layer.set_geometry(
                &shared.memory,
                &Polygons {
                    points: &points,
                    ring_start,
                    polygon_start,
                },
                feature,
            );
        }
    }

    // Four numbers a feature: floor and ceiling (metres), then 1 where each is above the sea, 0 above the ground
    /// Floors and ceilings of a volume layer
    #[wasm_bindgen(js_name = setVolumeHeights)]
    pub fn set_volume_heights(&mut self, id: u32, heights: &[f32]) {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<VolumeLayer>(id) {
            layer.set_heights(&shared.memory, heights);
        }
    }
}
