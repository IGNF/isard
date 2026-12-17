//! The network layer on wgpu: its page API (`bindings`) and its part of the frame. The layer itself, without a GPU, is
//! the target's (`isard_layers::networks::layer`), drawn from its list by `render::draw` through the renderer's
//! `encode`; on flat ground, where half floats can be drawn into, its halo as a heat map laid under the lines, drawn off
//! the frame from the scene's stages.

mod bindings;

use crate::layer::{Frame, Layer};
use isard_engine::layer::SceneLayer;
use isard_graphic_engine::renderer::draw::DrawList;
pub use isard_layers::networks::layer::NetworkLayer as SceneNetwork;
use isard_layers::networks::style::NetworkStyle;

/// The scene's network layer (which it derefs to)
pub struct NetworkLayer {
    scene: SceneNetwork,
}

impl std::ops::Deref for NetworkLayer {
    type Target = SceneNetwork;

    fn deref(&self) -> &SceneNetwork {
        &self.scene
    }
}

impl std::ops::DerefMut for NetworkLayer {
    fn deref_mut(&mut self) -> &mut SceneNetwork {
        &mut self.scene
    }
}

impl NetworkLayer {
    /// The network's layer (`SceneNetwork::new`'s arguments)
    fn new(
        engine: &crate::engine::Engine,
        (mercator, edges): (&[f64], &[u32]),
        lines: Option<(&[u32], &[f64])>,
        costs: Option<&[f32]>,
        style: NetworkStyle,
    ) -> Result<Self, String> {
        Ok(Self {
            scene: SceneNetwork::new(&engine.shared.memory, mercator, edges, lines, costs, style)?,
        })
    }
}

isard_engine::delegate_state!(NetworkLayer, scene);

impl Layer for NetworkLayer {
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
}
