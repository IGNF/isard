//! The circle layer on wgpu: its page API and its part of the frame. The layer itself, without a GPU, is the scene's
//! (`isard_scene::data::circles`), drawn from its list by `render::draw` (`Material::Circles`, its pipelines made from
//! its description: `Pipelines`).

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::Shared;
use crate::render::draw::steps::Steps;
use isard_engine::layer::SceneLayer;
use isard_graphic_engine::renderer::draw::{DrawList, Material};
pub use isard_scene::data::circles::CircleLayer;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// The circle layers' materials
const MATERIALS: [Material; 1] = [Material::Circles];

/// The circle layers' pipelines, made with the first layer drawing them
pub struct Pipelines {
    /// Group 3: the layer's uniforms
    pub layout: wgpu::BindGroupLayout,
    pub(crate) steps: Steps,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = crate::render::uniform_layout(device, "circles", None);
        let pipeline_layout = shared.pipeline_layout(
            device,
            "circles",
            &[&shared.overlay_layout, &shared.features_layout, &layout],
        );
        let steps = Steps::new(device, shared, pipeline_layout, ("circles", &MATERIALS));

        Self { layout, steps }
    }

    /// The circles' pipelines of the engine, made with its first layer drawing them
    pub fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .materials
            .circles
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

impl Layer for CircleLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        SceneLayer::prepare(self, &frame.scene())
    }

    fn draws(&self) -> Option<(&DrawList, &dyn crate::render::draw::Resources)> {
        Some((SceneLayer::list(self).0, self))
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some(SceneLayer::list(self))
    }
}

#[wasm_bindgen]
impl Engine {
    /// Circle layer of `feature_count` features: points (Mercator [0, 1], interleaved) and the feature of each
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `feature_count` features need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = addCircles)]
    pub fn add_circles(
        &mut self,
        points: &[f64],
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, crate::host::Error> {
        // The circles' pipelines made with the first layer drawing them
        Pipelines::of(&self.gpu.device, &self.shared);

        let layer = CircleLayer::new(&self.shared.memory, (points, feature), feature_count)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// New points for a circle layer (same features)
    #[wasm_bindgen(js_name = setCircles)]
    pub fn set_circles(&mut self, id: u32, points: &[f64], feature: &[u32]) {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<CircleLayer>(id) {
            layer.set_geometry(&shared.memory, points, feature);
        }
    }

    /// Circles lying on the ground (true) or facing the screen
    #[wasm_bindgen(js_name = setCircleAlignment)]
    pub fn set_circle_alignment(&mut self, id: u32, on_ground: bool) {
        if let Some(layer) = self.layer_mut::<CircleLayer>(id) {
            layer.on_ground = on_ground;
        }
    }

    /// The share of a circle layer's circles, their stroke included, their edge fades over (`MapLibre`'s
    /// `circle-blur`): 0 sharp, 1 opaque at their center only; negative, 0
    #[wasm_bindgen(js_name = setCircleBlur)]
    pub fn set_circle_blur(&mut self, id: u32, blur: f32) {
        if let Some(layer) = self.layer_mut::<CircleLayer>(id) {
            layer.blur = blur.max(0.0);
        }
    }
}
