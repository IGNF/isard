//! Vector tiles drawn as geometry on wgpu: the scene's layer (`isard_scene::cartography::vectors`: its tiles, its
//! sublayers, its draw list and its lists off the frame: the pixels' colors of its fills over the relief, the parts of
//! its lines over the relief they are sorted by), drawn from the scene's lists by `render::draw` through the renderer's
//! `encode`. The JavaScript API is in `bindings`, the style's loading for the page in `style`.

pub(crate) mod bindings;
#[cfg(target_arch = "wasm32")]
mod style;

use crate::layer::{Frame, Layer};
use crate::render::Shared;
use isard_graphic_engine::renderer::draw::{DrawList, Resources};
use std::rc::Rc;

/// A layer of vector tiles drawn as geometry: the scene's (its tiles, sublayers and lists), and the page's redraw
pub struct VectorLayer {
    /// The scene's layer
    pub scene: isard_scene::cartography::vectors::VectorLayer,
    /// Asks the page for a frame: what it waits for (a sorting read back, the relief's ground) comes with no frame
    redraw: Rc<dyn Fn()>,
}

impl VectorLayer {
    /// An empty layer: no sublayer until `set_sublayers`, no tile until a tile comes; `redraw` asks the page for a frame
    pub fn new(shared: &Shared, redraw: Rc<dyn Fn()>) -> Self {
        Self {
            scene: isard_scene::cartography::vectors::VectorLayer::new(&shared.memory),
            redraw,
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

        // Its fills of colors of their own over the relief wait for the relief's ground (a frame asked)
        let waits = !self.scene.varied.is_empty() && frame.ground_depth.is_none();
        // Its lines over the relief sorted by their parts
        let sorting = self.scene.finish(&scene);

        // Nothing else asks for the next frame (a still map draws none): without it the map would stay loading, never
        // idle, and its sorting never read back
        if waits || sorting {
            (self.redraw)();
        }

        waits || sorting
    }

    /// Its pixels' colors and its lines' parts over the relief, off the frame before its own draws
    fn scene_stages(&self) -> Vec<(&DrawList, &dyn Resources)> {
        self.scene
            .stages()
            .into_iter()
            .map(|list| (list, &self.scene as &dyn Resources))
            .collect()
    }

    /// Its list in the frame graph, its stencil prepared per sublayer's part (`DrawList::split`); its pixels' colors
    /// over the relief off the frame before it (`scene_stages`)
    fn scene_draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some((&self.scene.list, &self.scene))
    }

    /// Its list, drawn by `render::draw` in the frame's passes (the depth, the colors, the lights, the ids)
    fn draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some((&self.scene.list, &self.scene))
    }
}
