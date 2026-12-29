//! The lines of sight drawn (`map.addLineOfSight`), the same for every backend: the lines the page gave
//! (`crate::visibility::sight::SightLine`) and their outlines of the frame (`renderer::outlines`). A line is
//! drawn once the probes have measured it (`ProbeQueue::measure_sight`), in one color up to the first surface in the
//! way and in another past it.

use crate::visibility::probe::ProbeQueue;
use crate::visibility::sight::SightLine;
use crate::visibility::viewshed::Reach;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::outlines::{Band, Outlines};
use isard_map::camera::View;
use isard_map::ground::ReliefAltitude;
use isard_rhi::memory::Gpu;

/// The lines drawn and their outlines on the GPU
#[derive(Default)]
pub struct SightLines {
    lines: Vec<SightLine>,
    outlines: Outlines,
}

impl SightLines {
    /// The lines drawn from now on, none taking them off
    pub fn set(&mut self, lines: Vec<SightLine>) {
        self.lines = lines;
    }

    /// The lines drawn
    #[must_use]
    pub fn lines(&self) -> &[SightLine] {
        &self.lines
    }

    /// The relief along each line, loaded for it wherever the view is
    pub fn reaches(&self) -> impl Iterator<Item = Reach> + '_ {
        self.lines.iter().map(SightLine::reach)
    }

    /// The frame's outlines seen from `view` on a canvas of `canvas` device pixels (`pixel_ratio` of them a CSS
    /// pixel): each line measured by `probe` on what the last frames drew (`ground`: the relief under a point,
    /// `terrain`: whether the map has one; at `now`, ms), with the frames drawn anyway, none asked for the lines alone.
    /// A line is drawn once measured
    pub fn prepare(
        &mut self,
        gpu: &dyn Gpu,
        (view, canvas, pixel_ratio): (&View, (u32, u32), f32),
        probe: &mut ProbeQueue,
        (ground, terrain, now): (&dyn ReliefAltitude, bool, f64),
    ) {
        let mut bands = Vec::new();

        for line in &self.lines {
            let (Some(measure), _) = probe.measure_sight(line.ends, (Some(view), ground, terrain), now) else {
                continue;
            };
            let parts = SightLine::parts(&measure, probe.sight_ends(line.ends, view, ground));

            for (part, color) in parts.into_iter().zip(line.colors) {
                if let Some(segment) = part {
                    bands.push(Band {
                        segments: vec![segment],
                        color,
                        width: line.width * pixel_ratio,
                    });
                }
            }
        }

        self.outlines.prepare(gpu, &view.view_proj, canvas, &bands);
    }

    /// What the frame's walk lays over the scene (`SceneAnalyses::outlines`): the lines' outlines, none without a line
    #[must_use]
    pub fn lists(&self) -> Vec<Listed<'_>> {
        if self.lines.is_empty() {
            return Vec::new();
        }

        vec![self.outlines.listed()]
    }
}
