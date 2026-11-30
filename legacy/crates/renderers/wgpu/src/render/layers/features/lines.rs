//! The line layer on wgpu: its page API and its part of the frame. The layer itself, without a GPU, is the scene's
//! (`isard_scene::data::lines`), drawn from its list by `render::draw` (`Material::Lines`, its pipelines made from its
//! description: `Pipelines`); over the relief, through WebGPU, its pieces sorted by their parts here (`parts`: their
//! parts worked out on the GPU and read back), the scene drawing each bucket with the vertices of its parts.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::Shared;
use crate::render::draw::steps::Steps;
use isard_core::draw::{DrawList, Material};
use isard_engine::layer::SceneLayer;
pub use isard_scene::data::lines::LineLayer as SceneLines;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Geometry of a line layer: polylines in Mercator, each with its feature
pub use isard_graphic_engine::scene::polylines::Polylines;

/// Frames the relief's generation lasts before the pieces are sorted again for it
const SETTLED_FRAMES: u32 = 10;

/// The line layers' materials: on the ground and in space, opaque and through the stencil
const MATERIALS: [Material; 4] = [
    Material::Lines {
        translucent: false,
        lifted: false,
    },
    Material::Lines {
        translucent: true,
        lifted: false,
    },
    Material::Lines {
        translucent: false,
        lifted: true,
    },
    Material::Lines {
        translucent: true,
        lifted: true,
    },
];

/// The line layers' pipelines, made with the first layer drawing them
pub struct Pipelines {
    /// Group 3: the layer's uniforms and its line table
    pub layout: wgpu::BindGroupLayout,
    pub(crate) steps: Steps,
    /// The parts of the pieces over the relief, to sort them by (`parts`)
    parts: super::parts::PartsPipeline,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lines"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                crate::render::shared::table::layout_entry(1),
            ],
        });
        let pipeline_layout = shared.pipeline_layout(
            device,
            "lines",
            &[&shared.overlay_layout, &shared.features_layout, &layout],
        );
        let parts = {
            let pieces = MATERIALS[0].vertices().buffers[0];

            super::parts::PartsPipeline::new(
                device,
                &crate::render::shaders::module(device, &MATERIALS[0].shader()),
                &[Some(crate::render::draw::steps::buffer(
                    &pieces,
                    &crate::render::draw::steps::attributes(&pieces),
                ))],
                &shared.overlay_layout,
            )
        };

        Self {
            steps: Steps::new(device, shared, pipeline_layout, ("lines", &MATERIALS)),
            layout,
            parts,
        }
    }

    /// The lines' pipelines of the engine, made with its first layer drawing them
    pub fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .materials
            .lines
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// The scene's line layer (which it derefs to) and the sorting of its pieces by their parts over the relief under way
pub struct LineLayer {
    scene: SceneLines,
    pipelines: Rc<Pipelines>,
    sorting: Option<super::parts::PartsReading>,
    /// The relief's last generation and the frames it has lasted, to sort its pieces once it settles
    settling: (u64, u32),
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

/// A buffer of `usage` holding `bytes` (at least 4: a buffer is never empty)
#[inline(never)]
pub(crate) fn buffer(device: &wgpu::Device, usage: wgpu::BufferUsages, bytes: &[u8]) -> wgpu::Buffer {
    use wgpu::util::DeviceExt as _;

    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("features"),
        contents: if bytes.len() < 4 { &[0; 4] } else { bytes },
        usage,
    })
}

isard_engine::delegate_state!(LineLayer, scene);

impl Layer for LineLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        // A sorting read back is taken in before the draw is listed. Listed first, this frame would draw the pieces in
        // their new places with the buckets of the old ones: a piece in a bucket of fewer parts than it needs cuts
        // under the relief and vanishes, and on a still map no frame follows to put it right
        let reading = self.take_sorting(frame);

        SceneLayer::prepare(&mut self.scene, &frame.scene());

        // Its pieces over the relief sorted by their parts (the relief read from the overlay just prepared)
        let waits = reading || self.sort_pieces(frame);

        // Nothing else asks for the next frame (a still map draws none): without it the relief's settling would not be
        // counted, the sorting never read back, the map never idle
        if waits {
            (self.redraw)();
        }

        waits
    }

    fn draws(&self) -> Option<(&DrawList, &dyn crate::render::draw::Resources)> {
        Some((SceneLayer::list(&self.scene).0, &self.scene))
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_core::draw::Resources)> {
        Some(SceneLayer::list(&self.scene))
    }

    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_core::draw::Resources)> {
        SceneLayer::stages(&self.scene)
    }
}

impl LineLayer {
    /// The sorting under way, once read back: its pieces written in their new places with the first of each bucket
    /// (`set_sorted`); whether it is still being read back
    fn take_sorting(&mut self, frame: &Frame) -> bool {
        use super::parts::Read;
        use isard_core::mesh::pieces::by_parts;
        use isard_graphic_engine::scene::pieces::Piece;

        let Some(reading) = &self.sorting else {
            return false;
        };
        let laid = self.scene.laid();

        match reading.read(|parts, pieces: &[Piece]| by_parts(pieces, parts, laid)) {
            Read::Waiting => return true,
            Read::Done((pieces, starts)) => {
                self.scene
                    .set_sorted(&frame.shared.memory, reading.of(), (&pieces, starts));
            }
            Read::Failed => {}
        }
        self.sorting = None;

        false
    }

    /// Over the relief, its pieces on the ground sorted by their parts (`parts`): a sorting started once the relief
    /// settled since they were sorted (none under way: `take_sorting`); whether they wait to be
    fn sort_pieces(&mut self, frame: &Frame) -> bool {
        use super::parts::PartsReading;
        use crate::render::draw::groups::Described;
        use isard_graphic_engine::scene::pieces::Piece;

        let Some((source, _)) = frame.relief.filter(|_| self.scene.sortable()) else {
            return false;
        };
        let generation = source.generation();

        // Sorted again once the relief under them settles: not at each of its generations as it comes (sorting a
        // million pieces takes some 15 ms), drawn meanwhile as last sorted
        if self.settling.0 == generation {
            self.settling.1 += 1;
        } else {
            self.settling = (generation, 0);
        }

        let sorted = self.scene.sorted_at();
        let stale = sorted.is_none_or(|at| at != generation);

        if stale && (sorted.is_none() || self.settling.1 >= SETTLED_FRAMES) {
            let (pieces, serial) = self.scene.pieces();
            let buffer = frame.shared.memory.objects().buffer(pieces).clone();

            self.sorting = PartsReading::start(
                (frame.device, frame.queue),
                &self.pipelines.parts,
                (
                    &buffer,
                    size_of::<Piece>() as u64,
                    &self.scene.overlay().group(frame.shared),
                ),
                (serial, generation),
            );
        }

        stale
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
        // The lines' pipelines made with the first layer drawing them
        let pipelines = Pipelines::of(&self.gpu.device, &self.shared);
        let scene = SceneLines::new(
            &self.shared.memory,
            &geometry,
            (&heights, sea.unwrap_or(false)),
            feature_count,
        )?;
        let layer = LineLayer {
            scene,
            pipelines,
            sorting: None,
            settling: (0, 0),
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
