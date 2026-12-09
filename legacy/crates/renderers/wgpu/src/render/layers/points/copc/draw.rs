//! The draws of a point cloud: its look (the colors and sizes of its style, the ranges of its file), its nodes ready
//! drawn, with Eye-Dome Lighting when the style asks for it

use super::PointCloudLayer;
use super::source::Cloud;
use crate::layer::Frame;
use crate::render::PICK_ID_MAX;
use glam::DVec3;
use isard_engine::loading::State;
use isard_geodesy::body as geodesy;
use isard_graphic_engine::renderer::meshes::vertices::points::{COLOR, INTENSITY, RETURNS};
use isard_map::camera::View;
use isard_scene::lidar::points::{Draw, Look};
use lidar::traversal::NodeId;

/// A point picked in a point cloud (`pointCloudPoint`)
#[derive(Clone, Debug, PartialEq)]
pub struct PointCloudPoint {
    /// Longitude, latitude (degrees)
    pub lon_lat: [f64; 2],
    /// Metres above the ellipsoid
    pub height: f64,
    /// Its z in the file's vertical datum (metres)
    pub altitude: f64,
    /// Its LAS class
    pub classification: u8,
    /// Its intensity, as the file stores it
    pub intensity: u16,
    /// Its return's number
    pub return_number: u8,
    /// The returns of its pulse
    pub number_of_returns: u8,
    /// 8-bit color, files with colors only
    pub rgb: Option<[u8; 3]>,
}

#[cfg(target_arch = "wasm32")]
impl PointCloudPoint {
    /// As the page reads it (`PointCloudPoint`)
    pub fn to_js(&self) -> wasm_bindgen::JsValue {
        let [lon, lat] = self.lon_lat;
        let mut entries = vec![
            ("lonLat", crate::js::pair(lon, lat)),
            ("height", self.height.into()),
            ("altitude", self.altitude.into()),
            ("classification", self.classification.into()),
            ("intensity", self.intensity.into()),
            ("returnNumber", self.return_number.into()),
            ("numberOfReturns", self.number_of_returns.into()),
        ];

        if let Some([r, g, b]) = self.rgb {
            entries.push(("rgb", js_sys::Array::of3(&r.into(), &g.into(), &b.into()).into()));
        }

        crate::js::object(&entries)
    }
}

impl PointCloudLayer {
    /// The look of the style (`Look::of`): by RGB when the files have colors, the range of its ramp the altitudes of the
    /// files open, lowest to highest, or the first node's intensities
    fn look(&self) -> Look {
        let clouds = || self.open_sources().filter_map(|(_, source)| source.cloud.as_ref());
        let altitudes = clouds()
            .map(|cloud| {
                let vertical = cloud.crs.units.vertical;

                cloud.altitudes.map(|z| z * vertical)
            })
            .reduce(|[low, high], [min, max]| [low.min(min), high.max(max)]);

        Look::of(
            &self.style,
            clouds().next().is_some_and(Cloud::has_colors),
            altitudes,
            self.auto_intensity,
        )
    }

    /// The draws of the nodes selected and ready (`Draw::of`), and those nodes with the handle of their first point in
    /// the picking pass (24 bits: the nodes past them are not picked)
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
                let handle = first;

                first = first.saturating_add(node.points.count).min(PICK_ID_MAX);

                Some((
                    Draw::of(
                        view,
                        (node.anchor, node.up, node.base),
                        (
                            cloud.hierarchy.info.spacing * cloud.crs.units.metres,
                            level,
                            cloud.hierarchy.nodes[index].geodetic.y,
                        ),
                        (handle, node.points.count),
                    ),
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
    pub(super) fn point(&self, index: u32, vertex: &[u8]) -> Option<PointCloudPoint> {
        let ((slot, node), _) = self.picked_point(index)?;
        let source = self.source(slot)?;
        let cloud = source.cloud.as_ref()?;
        let Some(State::Ready(node_points)) = source.states.get(node) else {
            return None;
        };

        if vertex.len() < isard_graphic_engine::renderer::meshes::vertices::points::STRIDE {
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

        Some(PointCloudPoint {
            lon_lat: [geodetic.x, geodetic.y],
            height: geodetic.z,
            altitude: node_points.base + offset.dot(node_points.up),
            classification: vertex[COLOR + 3],
            intensity: u16::from_le_bytes([vertex[INTENSITY], vertex[INTENSITY + 1]]),
            return_number: vertex[RETURNS],
            number_of_returns: vertex[RETURNS + 1],
            rgb: cloud
                .has_colors()
                .then(|| [vertex[COLOR], vertex[COLOR + 1], vertex[COLOR + 2]]),
        })
    }

    /// The frame's draws written, with EDL when the style asks for it (strength, radius in device pixels)
    pub(super) fn prepare_nodes(&mut self, frame: &Frame) {
        let look = self.look();
        let (draws, picked) = self.draws(frame.view);
        let (strength, radius) = self.style.edl;
        let edl = (strength > 0.0).then_some((strength, radius * frame.pixel_ratio));

        self.draws.prepare(&frame.scene(), &look, &draws, edl);
        self.picked = picked;
    }
}
