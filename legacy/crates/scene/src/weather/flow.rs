//! A flow layer without a GPU: particles carried by a field of velocities (`isard_weather::flow`: the field, the
//! particles, the ring of their trails), their trails drawn on the globe and the relief, animated: wind maps,
//! currents. The ring is a table (one slot of rows written per step), drawn as segments from the oldest to the newest,
//! fading with their age, colored by the speed (`Material::Flow`, `flow.wgsl`). Drawn in 3D, the trails stay where they
//! are as the camera moves.

use crate::Frame;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Passes, Resources, Span};
use isard_graphic_engine::renderer::overlay::Overlay;
use isard_rhi::memory::{Buffer, Gpu, Table, TableFormat};
use isard_rhi::memory::{Group, Handle};
use isard_weather::flow::{Flow, Spawn};

/// Most speeds (and their colors) a style holds: as many as `flow.wgsl` reads
const MAX_SPEEDS: usize = 8;

/// The layer's uniforms, as `flow.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FlowUniforms {
    ring: [u32; 4],
    counts: [u32; 4],
    look: [f32; 4],
    speeds: [f32; MAX_SPEEDS],
    colors: [[f32; 4]; MAX_SPEEDS],
}

/// A flow layer: its particles, the ring of their positions in the GPU's memory
pub struct FlowLayer {
    /// Its field, particles and style
    pub flow: Flow,
    overlay: Overlay,
    uniforms: Buffer,
    /// The ring: a slot of rows a step (RGBA32F: Mercator offset, speed, whether it goes on)
    ring: Table,
    list: DrawList,
}

impl FlowLayer {
    /// A layer of `particles` particles (rounded up to whole rows of the table) with trails of `slots` positions, in
    /// `gpu`'s memory
    ///
    /// # Errors
    ///
    /// When the trails need a table past the GPU's largest texture
    pub fn new(gpu: &dyn Gpu, particles: usize, slots: usize) -> Result<Self, String> {
        let flow = Flow::new(particles, slots);
        let ring = gpu.table(TableFormat::Rgba32Float, flow.particles() * flow.ring().0)?;

        Ok(Self {
            flow,
            overlay: Overlay::new(gpu),
            uniforms: gpu.uniforms(size_of::<FlowUniforms>() as u64),
            ring,
            list: DrawList::default(),
        })
    }

    /// Its field: as `Flow::set_field` takes it; started again on another grid, the relief read over its new extent
    pub fn set_field(&mut self, (width, height): (usize, usize), (u, v): (Vec<f32>, Vec<f32>), bounds: &[f64]) {
        if self.flow.set_field(width, height, u, v, bounds) {
            self.overlay.invalidate();
        }
    }

    /// Moves the particles by `seconds` of the page's time, each slot of the ring written into `gpu`'s memory; whether
    /// they moved
    pub fn step(&mut self, gpu: &dyn Gpu, seconds: f64, spawn: &Spawn) -> bool {
        let ring = &self.ring;

        self.flow.step(seconds, spawn, |row, floats| {
            gpu.write_rows(ring, row as u32, bytemuck::cast_slice(floats));
        })
    }

    /// Lists this frame's draw (the segments of the trails of the particles that moved, from the oldest to the newest)
    /// and writes what it reads; whether it draws
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        // The trails of the particles that moved in any slot of the ring: the others have none
        let drawn = self.flow.drawn();
        let (slots, head, filled) = self.flow.ring();
        let style = &self.flow.style;

        self.list.clear(Passes::NONE);
        if filled < 2 || style.opacity <= 0.0 || drawn == 0 {
            return false;
        }

        let speed_count = style.speeds.len().min(MAX_SPEEDS);
        let mut uniforms = FlowUniforms {
            ring: [slots as u32, head as u32, filled as u32, self.flow.rows() as u32],
            counts: [drawn as u32, speed_count as u32, 0, 0],
            look: [style.width * frame.pixel_ratio as f32, style.height, style.opacity, 0.0],
            speeds: [0.0; MAX_SPEEDS],
            colors: [[0.0; 4]; MAX_SPEEDS],
        };

        uniforms.speeds[..speed_count].copy_from_slice(&style.speeds[..speed_count]);
        for (color, rgba) in uniforms.colors.iter_mut().zip(style.colors.as_chunks::<4>().0) {
            *color = *rgba;
        }
        frame.gpu.write(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        self.overlay.prepare(frame, self.flow.origin(), self.flow.extent());

        let segments = (drawn * (slots - 1)) as u32;

        self.list.clear(Material::Flow.passes());
        self.list.push_spans(
            Material::Flow,
            (Handle(0), Handle(0)),
            [Span::instances((0, segments), (0, 4))],
        );

        true
    }

    /// This frame's draw (`prepare`)
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }
}

impl isard_map::map::layers::Layer for FlowLayer {}

/// Its one draw: no vertices, its overlay, its uniforms and ring
impl Resources for FlowLayer {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        Some(Mesh {
            vertices: None,
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        Some(Bindings::Flow {
            overlay: self.overlay.bindings(),
            flow: Group::new(&self.uniforms, &[Some(self.ring.object())]),
        })
    }
}
