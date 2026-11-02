//! The draws of a point cloud: its look (the colors and sizes of its style, the ranges of its file), its nodes ready
//! drawn, with Eye-Dome Lighting when the style asks for it

use super::PointCloudLayer;
use crate::js;
use crate::layer::Frame;
use crate::render::PICK_ID_MAX;
use crate::render::points::{ColorBy, Draw, Look};
use crate::render::tiles3d::gpu::GpuPoints;
use crate::render::tiles3d::state::State;
use geo::body::geodesy;
use geo::view::camera::View;
use glam::DVec3;
use pointcloud::points::{COLOR, INTENSITY, RETURNS};
use pointcloud::traversal::NodeId;
use wasm_bindgen::JsValue;

impl PointCloudLayer {
    /// The look of the style: its colors (by RGB when the files have colors, else by class) and the range of its ramp
    /// (the altitudes of the files open, lowest to highest)
    fn look(&self) -> Look {
        let s = &self.style;
        let clouds = || self.open_sources().filter_map(|(_, s)| s.cloud.as_ref());
        let rgb = clouds().next().is_some_and(|c| c.layout.format >= 7);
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
                let z = clouds()
                    .map(|c| {
                        let h = &c.copc.header;

                        [h.min[2] * c.crs.units.vertical, h.max[2] * c.crs.units.vertical]
                    })
                    .reduce(|[a, b], [c, d]| [a.min(c), b.max(d)])
                    .unwrap_or([0.0, 100.0]);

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

    /// The draws of the nodes selected and ready, and those nodes with the handle of their first point in the picking
    /// pass (24 bits: the nodes past them are not picked)
    fn draws(&self, view: &View) -> (Vec<Draw>, Vec<(NodeId, u32)>) {
        let mut first = 0u32;

        self.selection
            .draw
            .iter()
            .filter_map(|&((slot, i), level)| {
                let source = self.source(slot)?;
                let cloud = source.cloud.as_ref()?;
                let Some(State::Ready(node)) = source.states.get(i) else {
                    return None;
                };
                let lat = cloud.hierarchy.nodes[i].geodetic.y;
                let spacing = cloud.hierarchy.info.spacing * cloud.crs.units.metres / f64::from(1u32 << level.min(31));
                let handle = first;
                let local = view.ecef_matrix(node.anchor);

                first = first.saturating_add(node.points.count).min(PICK_ID_MAX);

                Some((
                    Draw {
                        matrix: view.view_proj * local,
                        local,
                        up: node.up,
                        base: node.base,
                        spacing: spacing * view.pixels_per_metre(lat) * view.center_distance,
                        first: handle,
                    },
                    ((slot, i), handle),
                ))
            })
            .unzip()
    }

    /// The node of the point with picking handle `index`, and its rank there
    pub(super) fn picked_point(&self, index: u32) -> Option<(NodeId, u32)> {
        let k = self
            .picked
            .partition_point(|&(_, first)| first <= index)
            .checked_sub(1)?;
        let ((slot, node), first) = self.picked[k];
        let Some(State::Ready(n)) = self.source(slot)?.states.get(node) else {
            return None;
        };

        (index - first < n.points.count).then_some(((slot, node), index - first))
    }

    /// The point with picking handle `index` from its vertex's `bytes` (read back from its node): where it is, its
    /// class, intensity and returns, its color
    pub(super) fn point(&self, index: u32, v: &[u8]) -> Option<JsValue> {
        let ((slot, node), _) = self.picked_point(index)?;
        let source = self.source(slot)?;
        let cloud = source.cloud.as_ref()?;
        let Some(State::Ready(n)) = source.states.get(node) else {
            return None;
        };

        if v.len() < pointcloud::points::STRIDE {
            return None;
        }

        let f = |at: usize| f64::from(f32::from_le_bytes([v[at], v[at + 1], v[at + 2], v[at + 3]]));
        let offset = DVec3::new(f(0), f(4), f(8));
        let g = geodesy::from_ecef(n.anchor + offset);
        let mut entries = vec![
            ("lonLat", js::pair(g.x, g.y)),
            ("height", g.z.into()),
            ("altitude", (n.base + offset.dot(n.up)).into()),
            ("classification", v[COLOR + 3].into()),
            ("intensity", u16::from_le_bytes([v[INTENSITY], v[INTENSITY + 1]]).into()),
            ("returnNumber", v[RETURNS].into()),
            ("numberOfReturns", v[RETURNS + 1].into()),
        ];

        if cloud.layout.format >= 7 {
            let rgb = js_sys::Array::of3(&v[COLOR].into(), &v[COLOR + 1].into(), &v[COLOR + 2].into());

            entries.push(("rgb", rgb.into()));
        }

        Some(js::object(&entries))
    }

    /// The points of the nodes selected and ready, in the order of `draws`
    pub(super) fn drawn(&self) -> impl Iterator<Item = &GpuPoints> {
        self.selection
            .draw
            .iter()
            .filter_map(|&((slot, i), _)| match self.source(slot)?.states.get(i) {
                Some(State::Ready(node)) => Some(&node.points),
                _ => None,
            })
    }

    /// The frame's draws written, with EDL when the style asks for it (strength, radius in device pixels)
    pub(super) fn prepare_nodes(&mut self, frame: &Frame) {
        let look = self.look();
        let (draws, picked) = self.draws(frame.view);
        let (strength, radius) = self.style.edl;
        let edl = (strength > 0.0).then_some((strength, radius * frame.pixel_ratio));

        self.draws.prepare(frame, &look, &draws, edl);
        self.picked = picked;
    }
}
