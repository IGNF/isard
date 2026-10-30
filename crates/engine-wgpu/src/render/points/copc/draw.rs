//! The draws of a point cloud: its look (the colors and sizes of its style, the ranges of its file), its nodes ready
//! drawn, with Eye-Dome Lighting when the style asks for it

use super::PointCloudLayer;
use crate::layer::Frame;
use crate::render::points::{ColorBy, Draw, Look};
use crate::render::tiles3d::gpu::GpuPoints;
use crate::render::tiles3d::state::State;
use geo::view::camera::View;

impl PointCloudLayer {
    /// The look of the style: its colors (by RGB when the file has colors, else by class) and the range of its ramp
    fn look(&self) -> Look {
        let s = &self.style;
        let rgb = self.cloud.as_ref().is_some_and(|c| c.layout.format >= 7);
        let color_by = s
            .color_by
            .unwrap_or(if rgb { ColorBy::Rgb } else { ColorBy::Classification });
        let file = |range: [f64; 2], fallback: [f64; 2]| {
            if range.iter().all(|v| v.is_finite()) {
                range
            } else {
                fallback
            }
        };
        let range = match color_by {
            ColorBy::Elevation => {
                let z = self.cloud.as_ref().map_or([0.0, 100.0], |c| {
                    let h = &c.copc.header;

                    [h.min[2] * c.crs.units.vertical, h.max[2] * c.crs.units.vertical]
                });

                file(s.elevation, z)
            }
            ColorBy::Intensity => file(s.intensity, self.auto_intensity.unwrap_or([0.0, 65535.0])),
            _ => [0.0, 1.0],
        };

        Look {
            color_by,
            size: s.size,
            max_size: s.max_size,
            adaptive: s.adaptive,
            round: s.round,
            range,
        }
    }

    /// The draws of the nodes selected and ready
    fn draws(&self, view: &View) -> Vec<Draw> {
        let Some(cloud) = &self.cloud else {
            return Vec::new();
        };
        let info = &cloud.hierarchy.info;

        self.selection
            .draw
            .iter()
            .filter_map(|&(i, level)| {
                let Some(State::Ready(node)) = self.states.get(i) else {
                    return None;
                };
                let lat = cloud.hierarchy.nodes[i].geodetic.y;
                let spacing = info.spacing * cloud.crs.units.metres / f64::from(1u32 << level.min(31));

                Some(Draw {
                    matrix: view.view_proj * view.ecef_matrix(node.anchor),
                    up: node.up,
                    base: node.base,
                    spacing: spacing * view.pixels_per_metre(lat) * view.center_distance,
                })
            })
            .collect()
    }

    /// The points of the nodes selected and ready, in the order of `draws`
    pub(super) fn drawn(&self) -> impl Iterator<Item = &GpuPoints> {
        self.selection
            .draw
            .iter()
            .filter_map(|&(i, _)| match self.states.get(i) {
                Some(State::Ready(node)) => Some(&node.points),
                _ => None,
            })
    }

    /// The frame's draws written, with EDL when the style asks for it (strength, radius in device pixels)
    pub(super) fn prepare_nodes(&mut self, frame: &Frame) {
        let look = self.look();
        let draws = self.draws(frame.view);
        let (strength, radius) = self.style.edl;
        let edl = (strength > 0.0).then_some((strength, radius * frame.pixel_ratio));

        self.draws.prepare(frame, &look, &draws, edl);
    }
}
