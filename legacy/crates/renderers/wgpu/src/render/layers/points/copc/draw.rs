//! What a point cloud gives the graphic engine to draw (`renderer::points`): its look (the colors and sizes of its
//! style, the ranges of its files), the nodes the streaming draws placed from the view, their points sized by the
//! level of the nodes drawn under them (`renderer::points::size_level`), Eye-Dome Lighting when the style asks for it;
//! and the point picked, read from its vertex

use super::{NodePoints, PointCloudLayer};
use crate::layer::Frame;
use glam::DVec3;
use isard_geodesy::body as geodesy;
use isard_graphic_engine::renderer::edl::Shading;
use isard_graphic_engine::renderer::meshes::vertices::points::{COLOR, INTENSITY, RETURNS};
use isard_graphic_engine::renderer::picking::Hit;
use isard_graphic_engine::renderer::points::{PointColor, PointLook, PointNode, PointsFrame, size_level};
use isard_map::camera::View;
use lidar::stream::{ColorBy, Style};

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
    /// The look of the style (`look_of`): by RGB when the files have colors, the range of its ramp the altitudes of
    /// the files open, lowest to highest, or the first node's intensities
    fn look(&self) -> PointLook {
        let clouds = || self.clouds.iter().flatten();
        let altitudes = clouds()
            .map(|cloud| {
                let vertical = cloud.crs.units.vertical;

                cloud.altitudes.map(|z| z * vertical)
            })
            .reduce(|[low, high], [min, max]| [low.min(min), high.max(max)]);

        look_of(
            &self.style,
            clouds().next().is_some_and(|cloud| cloud.colors),
            altitudes,
            self.auto_intensity,
        )
    }

    /// The nodes drawn, placed from `view` (`place_node`), their points sized by the level of the nodes drawn under
    /// them
    fn nodes(&self, view: &View) -> Vec<PointNode> {
        let Some(source) = &self.source else {
            return Vec::new();
        };
        let tree = self.streaming.tree();
        let drawn: std::collections::HashSet<u32> = self.drawn.iter().copied().collect();
        let is_drawn = |node: u32| drawn.contains(&node);

        self.drawn
            .iter()
            .filter_map(|&node| {
                let points = self.streaming.content(node)?;
                let level = size_level(tree, node, &is_drawn);
                let spacing = source.spacing(tree.key(node), level)?;

                Some(place_node(view, points, spacing, node))
            })
            .collect()
    }

    /// The points of the node a point picked names, while it is still on the GPU
    pub(super) fn picked_node(&self, hit: &Hit) -> Option<&NodePoints> {
        self.streaming.content(hit.node?)
    }

    /// The point picked from its vertex's `bytes` (read back from its node): where it is, its class, intensity and
    /// returns, its color
    pub(super) fn point(&self, hit: &Hit, vertex: &[u8]) -> Option<PointCloudPoint> {
        let node_points = self.picked_node(hit)?;
        let cloud = self.cloud_of(hit.node?)?;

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
                .colors
                .then(|| [vertex[COLOR], vertex[COLOR + 1], vertex[COLOR + 2]]),
        })
    }

    /// The frame's draws written, with EDL when the style asks for it (strength, radius in CSS pixels)
    pub(super) fn prepare_nodes(&mut self, frame: &Frame) {
        let look = self.look();
        let nodes = self.nodes(frame.view);
        let (strength, radius) = self.style.edl;
        let shading = (strength > 0.0).then_some(Shading {
            strength,
            radius_px: radius * frame.pixel_ratio,
        });
        let points_frame = PointsFrame {
            size: (frame.camera.width, frame.camera.height),
            pixel_ratio: frame.pixel_ratio,
            canvas: frame.canvas,
            near_far: (frame.view.near, frame.view.far),
        };

        self.draws
            .prepare((&frame.shared.memory, &points_frame), &look, &nodes, shading);
    }
}

/// The look of a cloud's `style`: colored by RGB when its files have colors (`rgb`), else by class, unless the style
/// says; the range of its ramp the style's, else the files' altitudes (`altitudes`, metres: 0 to 100 without) or the
/// first node's intensities (`intensities`: the whole of 16 bits without)
fn look_of(style: &Style, rgb: bool, altitudes: Option<[f64; 2]>, intensities: Option<[f64; 2]>) -> PointLook {
    let color_by = style
        .color_by
        .unwrap_or(if rgb { ColorBy::Rgb } else { ColorBy::Classification });
    let given = |range: [f64; 2], fallback: [f64; 2]| {
        if range.iter().all(|v| v.is_finite()) {
            range
        } else {
            fallback
        }
    };
    let range = match color_by {
        ColorBy::Elevation => given(style.elevation, altitudes.unwrap_or([0.0, 100.0])),
        ColorBy::Intensity => given(style.intensity, intensities.unwrap_or([0.0, 65535.0])),
        _ => [0.0, 1.0],
    };

    PointLook {
        color: match color_by {
            ColorBy::Rgb => PointColor::Rgb,
            ColorBy::Classification => PointColor::Classification,
            ColorBy::Elevation => PointColor::Elevation,
            ColorBy::Intensity => PointColor::Intensity,
        },
        size: style.size,
        max_size: style.max_size,
        adaptive: style.adaptive,
        round: style.round,
        range,
    }
}

/// A node drawn from `view`: its points' anchor (ECEF), the vertical there and the anchor's altitude; the spacing of its
/// points (metres) at the level they are sized at and the latitude of its center; its node in the tree
fn place_node(view: &View, node: &NodePoints, (spacing, lat): (f64, f64), key: u32) -> PointNode {
    let local = view.ecef_matrix(node.anchor);

    PointNode {
        to_clip: view.view_proj * local,
        local,
        up: node.up,
        base: node.base,
        spacing: spacing * view.pixels_per_metre(lat) * view.center_distance,
        node: key,
        count: node.points.count,
    }
}
