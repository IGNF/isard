//! The draws of a point cloud: its look (the colors and sizes of its style, the ranges of its file), its nodes ready
//! drawn, with Eye-Dome Lighting when the style asks for it

use super::PointCloudLayer;
use super::source::Cloud;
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
        let style = &self.style;
        let clouds = || self.open_sources().filter_map(|(_, source)| source.cloud.as_ref());
        let rgb = clouds().next().is_some_and(Cloud::has_colors);
        let color_by = style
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
                let altitudes = clouds()
                    .map(|cloud| {
                        let header = &cloud.copc.header;
                        let vertical = cloud.crs.units.vertical;

                        [header.min[2] * vertical, header.max[2] * vertical]
                    })
                    .reduce(|[low, high], [min, max]| [low.min(min), high.max(max)])
                    .unwrap_or([0.0, 100.0]);

                file(style.elevation, altitudes)
            }
            ColorBy::Intensity => file(style.intensity, self.auto_intensity.unwrap_or([0.0, 65535.0])),
            _ => [0.0, 1.0],
        };

        Look {
            color_by,
            size: style.size,
            max_size: style.max_size,
            adaptive: style.adaptive,
            round: style.round,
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
            .filter_map(|&((slot, index), level)| {
                let source = self.source(slot)?;
                let cloud = source.cloud.as_ref()?;
                let Some(State::Ready(node)) = source.states.get(index) else {
                    return None;
                };
                let lat = cloud.hierarchy.nodes[index].geodetic.y;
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
                    ((slot, index), handle),
                ))
            })
            .unzip()
    }

    /// The node of the point with picking handle `index`, and its rank there
    pub(super) fn picked_point(&self, index: u32) -> Option<(NodeId, u32)> {
        let last = self
            .picked
            .partition_point(|&(_, first)| first <= index)
            .checked_sub(1)?;
        let ((slot, node), first) = self.picked[last];
        let Some(State::Ready(node_points)) = self.source(slot)?.states.get(node) else {
            return None;
        };

        (index - first < node_points.points.count).then_some(((slot, node), index - first))
    }

    /// The point with picking handle `index` from its vertex's `bytes` (read back from its node): where it is, its
    /// class, intensity and returns, its color
    pub(super) fn point(&self, index: u32, vertex: &[u8]) -> Option<JsValue> {
        let ((slot, node), _) = self.picked_point(index)?;
        let source = self.source(slot)?;
        let cloud = source.cloud.as_ref()?;
        let Some(State::Ready(node_points)) = source.states.get(node) else {
            return None;
        };

        if vertex.len() < pointcloud::points::STRIDE {
            return None;
        }

        let float = |at: usize| {
            f64::from(f32::from_le_bytes([
                vertex[at],
                vertex[at + 1],
                vertex[at + 2],
                vertex[at + 3],
            ]))
        };
        let offset = DVec3::new(float(0), float(4), float(8));
        let geodetic = geodesy::from_ecef(node_points.anchor + offset);
        let mut entries = vec![
            ("lonLat", js::pair(geodetic.x, geodetic.y)),
            ("height", geodetic.z.into()),
            ("altitude", (node_points.base + offset.dot(node_points.up)).into()),
            ("classification", vertex[COLOR + 3].into()),
            (
                "intensity",
                u16::from_le_bytes([vertex[INTENSITY], vertex[INTENSITY + 1]]).into(),
            ),
            ("returnNumber", vertex[RETURNS].into()),
            ("numberOfReturns", vertex[RETURNS + 1].into()),
        ];

        if cloud.has_colors() {
            let rgb = js_sys::Array::of3(
                &vertex[COLOR].into(),
                &vertex[COLOR + 1].into(),
                &vertex[COLOR + 2].into(),
            );

            entries.push(("rgb", rgb.into()));
        }

        Some(js::object(&entries))
    }

    /// The points of the nodes selected and ready, in the order of `draws`
    pub(super) fn drawn(&self) -> impl Iterator<Item = &GpuPoints> {
        self.selection
            .draw
            .iter()
            .filter_map(|&((slot, node), _)| match self.source(slot)?.states.get(node) {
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
