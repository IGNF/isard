//! Lines of sight drawn (`setSightLines`): each line in space from its first point to its second, in one color up to the
//! first surface in the way and in another past it, as the viewshed's cones are drawn (`viewshed/outline.wgsl`: a band
//! a few pixels wide, faint behind the scene). Each line's first surface is measured by the probes
//! (`surface::line_of_sight`), again as the tiles arrive; a line is drawn once measured

use crate::engine::Engine;
use crate::engine::analysis::viewshed::{OutlineUniforms, bands, outline_pipelines, uniform_entry};
use crate::render::shaders;
use glam::{DVec2, DVec3};
use isard_core::analysis::viewshed::Reach;
use isard_core::view::camera::View;
use isard_graphic_engine::shaders::Shader;
use wasm_bindgen::prelude::*;

/// Numbers of a line the page gives: its ends (as `lineOfSight`), its colors seen and hidden (RGB 0-1), its width
const NUMBERS: usize = 13;

/// A line: its ends, colors and width (CSS pixels); each color's uniforms and group, this frame's band of each
struct Line {
    ends: [f64; 6],
    colors: [[f32; 3]; 2],
    width: f32,
    groups: [(wgpu::Buffer, wgpu::BindGroup); 2],
    bands: [Option<(wgpu::Buffer, u32)>; 2],
}

/// The lines, their pipelines (faint, solid) and their groups' layout
pub(in crate::engine) struct Sights {
    lines: Vec<Line>,
    pipelines: [wgpu::RenderPipeline; 2],
    layout: wgpu::BindGroupLayout,
}

impl Sights {
    fn new(engine: &Engine) -> Self {
        let device = &engine.gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sight lines"),
            entries: &[uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, false)],
        });
        let module = shaders::module(device, &Shader::Outline);

        Self {
            lines: Vec::new(),
            pipelines: outline_pipelines(engine, &layout, &module),
            layout,
        }
    }

    /// A color's uniforms and group
    fn group(&self, device: &wgpu::Device) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sight line"),
            size: size_of::<OutlineUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sight line"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });

        (buffer, group)
    }
}

/// Metres round a line of sight its relief is loaded within (`Sights::reaches`)
const CORRIDOR: f64 = 100.0;

impl Sights {
    /// The lines' reaches: the relief along each, which the probe measures them on wherever the view is
    pub(in crate::engine) fn reaches(&self) -> impl Iterator<Item = Reach> {
        self.lines.iter().map(|l| Reach {
            from: DVec2::new(l.ends[0], l.ends[1]),
            to: DVec2::new(l.ends[3], l.ends[4]),
            range: CORRIDOR,
        })
    }
}

impl Engine {
    /// Whether lines of sight are drawn
    pub(in crate::engine) fn wants_sights(&self) -> bool {
        self.sights.is_some()
    }

    /// The lines' bands in the local frame of `view` (`size`: the canvas, device pixels), from their last measures
    pub(in crate::engine) fn prepare_sights(&mut self, view: &View, size: (u32, u32)) {
        let Some(mut sights) = self.sights.take() else {
            return;
        };

        for line in &mut sights.lines {
            line.bands = [None, None];

            let Some(measure) = self.measure_sight(line.ends, false) else {
                continue;
            };
            let (from, to) = self.sight_ends(line.ends, view);
            let stop = if measure.seen {
                to
            } else {
                from.lerp(to, measure.fraction.clamp(0.0, 1.0))
            };
            let segments: [Option<[DVec3; 2]>; 2] = [Some([from, stop]), (!measure.seen).then_some([stop, to])];

            for (k, segment) in segments.iter().enumerate() {
                let Some(segment) = segment else {
                    continue;
                };
                let [r, g, b] = line.colors[k];

                self.gpu.queue.write_buffer(
                    &line.groups[k].0,
                    0,
                    bytemuck::bytes_of(&OutlineUniforms {
                        matrix: crate::render::clip_matrix(&view.view_proj),
                        color: [r, g, b, 1.0],
                        size: [size.0 as f32, size.1 as f32, line.width * self.pixel_ratio as f32, 0.0],
                    }),
                );
                line.bands[k] = Some(bands(&self.gpu.device, &[*segment]));
            }
        }
        self.sights = Some(sights);
    }

    /// Draws the lines over the frame's depth: faint behind the scene, solid where nothing hides them
    pub(in crate::engine) fn draw_sights(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(sights) = &self.sights else {
            return;
        };

        for pipeline in &sights.pipelines {
            pass.set_pipeline(pipeline);
            for line in &sights.lines {
                for (k, bands) in line.bands.iter().enumerate() {
                    if let Some((buffer, count)) = bands {
                        pass.set_bind_group(0, &line.groups[k].1, &[]);
                        pass.set_vertex_buffer(0, buffer.slice(..));
                        pass.draw(0..*count, 0..1);
                    }
                }
            }
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// The lines of sight drawn: 13 numbers each (`NUMBERS`)
    #[wasm_bindgen(js_name = setSightLines)]
    pub fn set_sight_lines(&mut self, lines: &[f64]) {
        if lines.len() < NUMBERS {
            self.sights = None;
            (self.redraw)();
            return;
        }

        let mut sights = self.sights.take().unwrap_or_else(|| Sights::new(self));
        let mut kept = std::mem::take(&mut sights.lines).into_iter();

        sights.lines = lines
            .as_chunks::<NUMBERS>()
            .0
            .iter()
            .map(|n| {
                let color = |at: usize| [n[at], n[at + 1], n[at + 2]].map(|v| (v as f32).clamp(0.0, 1.0));
                // A line's groups kept from the last lines, made for the ones past them
                let groups = kept.next().map_or_else(
                    || [sights.group(&self.gpu.device), sights.group(&self.gpu.device)],
                    |l| l.groups,
                );

                Line {
                    ends: [n[0], n[1], n[2], n[3], n[4], n[5]],
                    colors: [color(6), color(9)],
                    width: if n[12].is_finite() && n[12] > 0.0 {
                        n[12].min(32.0) as f32
                    } else {
                        3.0
                    },
                    groups,
                    bands: [None, None],
                }
            })
            .collect();
        self.sights = Some(sights);
        (self.redraw)();
    }
}
