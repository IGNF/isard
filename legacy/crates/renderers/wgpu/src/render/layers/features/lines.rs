//! The line layer on wgpu: its page API and its part of the frame. The layer itself, without a GPU, is the target's
//! (`isard_layers::feature_layers::lines`), drawn from its lists by `render::draw` through the renderer's `encode`,
//! the pass sorting its pieces by their parts over the relief among them (`isard_graphic_engine::renderer::parts`).

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use isard_engine::layer::SceneLayer;
use isard_graphic_engine::renderer::draw::DrawList;
pub use isard_layers::feature_layers::lines::LineLayer as SceneLines;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Geometry of a line layer: polylines in Mercator, each with its feature
pub use isard_graphic_engine::scene::polylines::Polylines;

/// The target's line layer (which it derefs to), and how it asks the page for a frame
pub struct LineLayer {
    scene: SceneLines,
    /// Asks the page for a frame: what it waits for (the relief to settle, a sorting read back) comes with no frame
    redraw: Rc<dyn Fn()>,
}

impl std::ops::Deref for LineLayer {
    type Target = SceneLines;

    fn deref(&self) -> &SceneLines {
        &self.scene
    }
}

impl std::ops::DerefMut for LineLayer {
    fn deref_mut(&mut self) -> &mut SceneLines {
        &mut self.scene
    }
}

isard_engine::delegate_state!(LineLayer, scene);

impl Layer for LineLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        let waits = SceneLayer::prepare(&mut self.scene, &frame.scene());

        // Nothing else asks for the next frame (a still map draws none): without it the relief's settling would not be
        // counted, the sorting never read back, the map never idle
        if waits {
            (self.redraw)();
        }

        waits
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
}

#[wasm_bindgen]
impl Engine {
    /// Line layer of `feature_count` features: polylines given by their points (Mercator [0, 1], interleaved), the
    /// first point of each (`start`, one more entry than lines) and the feature each one belongs to
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the features or the lines need a table past the GPU's largest texture
    // `heights`: metres, one per point, the lines in space (above the ground, or the sea if `sea`); none: draped
    #[wasm_bindgen(js_name = addLines)]
    pub fn add_lines(
        &mut self,
        points: &[f64],
        start: &[u32],
        feature: &[u32],
        feature_count: usize,
        heights: Option<Vec<f64>>,
        sea: Option<bool>,
    ) -> Result<u32, crate::host::Error> {
        let geometry = Polylines { points, start, feature };
        let heights = heights.unwrap_or_default();
        let scene = SceneLines::new(
            &self.shared.memory,
            &geometry,
            (&heights, sea.unwrap_or(false)),
            feature_count,
        )?;
        let layer = LineLayer {
            scene,
            redraw: self.redraw.clone(),
        };

        Ok(self.add_layer(Box::new(layer)))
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
        sea: Option<bool>,
    ) -> Result<(), crate::host::Error> {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<LineLayer>(id) {
            layer.sea = sea.unwrap_or(false);
            layer.set_geometry(
                &shared.memory,
                &Polylines { points, start, feature },
                &heights.unwrap_or_default(),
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
