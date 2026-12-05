//! Vector tiles drawn as geometry on wgpu: the scene's layer (`isard_scene::cartography::vectors`: its tiles, its sublayers, its
//! draw list) with the passes of its own the backend adds: the pixels' colors of its fills over the relief (each
//! pixel's ground point, then each tile's triangles of the varied sublayers, `offscreen`), the sorting of its lines by
//! their parts over the relief (`sort`, through WebGPU only).
//!
//! The pipelines are the engine's (`Pipelines`), shared by the layers: the tiles' draws are drawn from the scene's lists
//! by `render::draw` through the renderer's `encode`, these are the passes of their own. The JavaScript API is in
//! `bindings`, the style's loading for the page in `style`.

pub(crate) mod bindings;
mod sort;
#[cfg(target_arch = "wasm32")]
mod style;

use crate::layer::{Frame, Layer};
use crate::render::Shared;
use crate::render::shaders;
use crate::render::shared::overlay;
use isard_graphic_engine::renderer::draw::{DrawList, Material, Resources};
use isard_graphic_engine::shaders::Shader;
use std::rc::Rc;

/// The pipelines of the vector tile layers, made with the first: the passes of their own (the lines' sorting)
pub struct Pipelines {
    /// The parts of a tile's pieces over the relief, to sort them by (`sort`)
    parts: crate::render::layers::features::parts::PartsPipeline,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        Self {
            parts: crate::render::layers::features::parts::PartsPipeline::new(
                device,
                &shaders::module(device, &Shader::VectorLines),
                &[Some(isard_rhi::wgpu::pipeline::buffer(
                    &LINES.vertices().buffers[0],
                    &isard_rhi::wgpu::pipeline::attributes(&LINES.vertices().buffers[0]),
                ))],
                &shared.overlay_layout,
            ),
        }
    }

    /// The pipelines of the engine's vector tile layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .vectors
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// A layer of vector tiles drawn as geometry: the scene's (its tiles, sublayers and list), and the passes of its own
/// on wgpu
pub struct VectorLayer {
    /// The scene's layer
    pub scene: isard_scene::cartography::vectors::VectorLayer,
    /// The engine's shared state: the GPU's memory its tiles are in, the groups made from their description
    shared: Rc<Shared>,
    pipelines: Rc<Pipelines>,
    /// A tile's pieces being sorted by their parts over the relief (`sort`)
    sorting: Option<sort::Sorting>,
    /// Asks the page for a frame: what it waits for (a sorting read back, the relief's ground) comes with no frame
    redraw: Rc<dyn Fn()>,
}

impl VectorLayer {
    /// An empty layer: no sublayer until `set_sublayers`, no tile until a tile comes; `redraw` asks the page for a frame
    pub fn new(device: &wgpu::Device, shared: &Rc<Shared>, redraw: Rc<dyn Fn()>) -> Self {
        Self {
            scene: isard_scene::cartography::vectors::VectorLayer::new(&shared.memory),
            shared: shared.clone(),
            pipelines: Pipelines::of(device, shared),
            sorting: None,
            redraw,
        }
    }

    /// Over the relief, sorts a tile's pieces by their parts (`sort`): the sorting under way taken in once read back,
    /// else one started for a tile whose lines show and whose relief changed since it was sorted; whether one is under
    /// way (a frame asked for)
    fn sort_pieces(&mut self, frame: &Frame) -> bool {
        let Some((source, _)) = frame.relief else {
            self.sorting = None;

            return false;
        };
        let generation = source.generation();

        if let Some(sorting) = &self.sorting {
            // A native device maps its buffers when polled (the browser's WebGPU by itself)
            let _ = frame.device.poll(wgpu::PollType::Poll);
            if !sorting.finish(&self.shared.memory, self.scene.streaming.content_mut(sorting.key())) {
                return true;
            }
            self.sorting = None;
        }

        let next = self.scene.tiles().find(|(_, t)| {
            t.shown.1 && t.uploaded.pieces.size() > 0 && t.sorted.as_ref().is_none_or(|(at, _)| *at != generation)
        });

        self.sorting = next.and_then(|(key, tile)| {
            sort::Sorting::start(
                ((frame.device, frame.queue), &self.shared.memory),
                &self.pipelines.parts,
                (key, tile, &overlay::group(&self.shared, &tile.overlay)),
                generation,
            )
        });

        self.sorting.is_some()
    }
}

/// A vector style's lines, as their parts are sorted by over the relief (`sort`: through WebGPU only)
const LINES: Material = Material::TileLines { translucent: false };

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
        let sorting = self.sort_pieces(frame);

        self.scene.finish(&scene);
        // Nothing else asks for the next frame (a still map draws none): without it the map would stay loading, never
        // idle, and its sorting never read back
        if waits || sorting {
            (self.redraw)();
        }

        waits || sorting
    }

    /// Its pixels' colors over the relief, off the frame before its own draws
    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        self.scene
            .stages()
            .into_iter()
            .map(|list| {
                (
                    list,
                    &self.scene as &dyn isard_graphic_engine::renderer::draw::Resources,
                )
            })
            .collect()
    }

    /// Its list in the frame graph, its stencil prepared per sublayer's part (`DrawList::split`); its pixels' colors
    /// over the relief off the frame before it (`scene_stages`)
    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some((&self.scene.list, &self.scene))
    }

    /// Its list, drawn by `render::draw` in the frame's passes (the depth, the colors, the lights, the ids)
    fn draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some((&self.scene.list, &self.scene))
    }
}
