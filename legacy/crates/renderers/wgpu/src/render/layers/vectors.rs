//! Vector tiles drawn as geometry on wgpu: the scene's layer (`isard_scene::cartography::vectors`: its tiles, its
//! sublayers, its draw list and its lists off the frame: its fills and lines into the ground's pages over the relief),
//! drawn from the scene's lists by `render::draw` through the renderer's
//! `encode`. The JavaScript API is in `bindings`, the style's loading for the page in `style`.

pub(crate) mod bindings;
#[cfg(target_arch = "wasm32")]
mod style;

use crate::layer::{Frame, Layer};
use crate::render::Shared;
use isard_graphic_engine::renderer::draw::{DrawList, Resources};

/// A layer of vector tiles drawn as geometry: the scene's (its tiles, sublayers and lists)
pub struct VectorLayer {
    /// The scene's layer
    pub scene: isard_scene::cartography::vectors::VectorLayer,
}

impl VectorLayer {
    /// An empty layer: no sublayer until `set_sublayers`, no tile until a tile comes
    pub fn new(shared: &Shared) -> Self {
        Self {
            scene: isard_scene::cartography::vectors::VectorLayer::new(&shared.memory),
        }
    }
}

isard_engine::delegate_state!(VectorLayer, scene);

impl Layer for VectorLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        let scene = frame.scene();

        if !self.scene.prepare(&scene) {
            return false;
        }

        self.scene.finish(&scene);

        false
    }

    /// Its fills and lines into the ground's pages over the relief, off the frame before its own draws
    fn scene_stages(&self) -> Vec<(&DrawList, &dyn Resources)> {
        self.scene
            .stages()
            .into_iter()
            .map(|list| (list, &self.scene as &dyn Resources))
            .collect()
    }

    /// Its list in the frame graph, its stencil prepared per sublayer's part (`DrawList::split`); its fills and lines
    /// over the relief off the frame before it (`scene_stages`)
    fn scene_draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some((&self.scene.list, &self.scene))
    }

    /// Its list, drawn by `render::draw` in the frame's passes (the depth, the colors, the lights, the ids)
    fn draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some((&self.scene.list, &self.scene))
    }
}
