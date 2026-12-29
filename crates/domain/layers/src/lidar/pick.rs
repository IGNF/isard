//! Domain · lidar — a point picked: its vertex, read back from the GPU, placed where its node is anchored (longitude,
//! latitude, height above the ellipsoid, altitude above the file's vertical datum there), with what the file says of it
//! (class, intensity, returns, color)

use crate::lidar::frame::Units;
use glam::DVec3;
use isard_geodesy::body as geodesy;
use isard_graphic_engine::renderer::meshes::vertices::points::{COLOR, INTENSITY, RETURNS, STRIDE};

/// A point picked in a point cloud (the page's `PointCloudPoint`)
#[derive(Clone, Debug, PartialEq)]
pub struct PointCloudPoint {
    /// Longitude, latitude (degrees)
    pub lon_lat: [f64; 2],
    /// Metres above the ellipsoid
    pub height: f64,
    /// Its z in the file's vertical datum (metres): its height above the datum's ground where it stands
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

/// Where a node's points are: the anchor of their positions (ECEF), the vertical there, the altitude of the anchor (the
/// file's vertical datum, metres)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    /// The ECEF position the vertices' offsets start from
    pub position: DVec3,
    /// The vertical at it (ECEF axes, unit)
    pub up: DVec3,
    /// Its altitude
    pub base: f64,
}

/// The point of a `vertex` (`meshes::vertices::points`, read back from its node) of a node anchored at `anchor`, from a
/// file of `units`, with colors (`colors`) or not; none for fewer bytes than a vertex
#[must_use]
pub fn point(vertex: &[u8], anchor: &Anchor, units: &Units, colors: bool) -> Option<PointCloudPoint> {
    let vertex = vertex.get(..STRIDE)?;
    let float = |at: usize| {
        f64::from(f32::from_le_bytes([
            vertex[at],
            vertex[at + 1],
            vertex[at + 2],
            vertex[at + 3],
        ]))
    };
    let offset = DVec3::new(float(0), float(4), float(8));
    let geodetic = geodesy::from_ecef(anchor.position + offset);

    Some(PointCloudPoint {
        lon_lat: [geodetic.x, geodetic.y],
        height: geodetic.z,
        // Not along the anchor's vertical, which leaves the ground by its curvature (6 m at 9 km) and the geoid's slope
        altitude: geodetic.z - units.ground(geodetic.x, geodetic.y),
        classification: vertex[COLOR + 3],
        intensity: u16::from_le_bytes([vertex[INTENSITY], vertex[INTENSITY + 1]]),
        return_number: vertex[RETURNS],
        number_of_returns: vertex[RETURNS + 1],
        rgb: colors.then(|| [vertex[COLOR], vertex[COLOR + 1], vertex[COLOR + 2]]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_placed_from_its_node_s_anchor() {
        let position = geodesy::to_ecef(2.35, 48.85, 100.0);
        let [_, _, up] = geodesy::enu(2.35, 48.85);
        let anchor = Anchor {
            position,
            up,
            base: 50.0,
        };
        // The datum 50 m above the ellipsoid
        let units = Units {
            geoid: false,
            vertical: 1.0,
            metres: 1.0,
            offset: 50.0,
        };
        let mut vertex = [0u8; STRIDE];
        let offset = (up * 10.0).as_vec3();

        vertex[..12].copy_from_slice(bytemuck::cast_slice(&offset.to_array()));
        vertex[COLOR..COLOR + 4].copy_from_slice(&[10, 20, 30, 6]);
        vertex[INTENSITY..INTENSITY + 2].copy_from_slice(&300u16.to_le_bytes());
        vertex[RETURNS..RETURNS + 2].copy_from_slice(&[1, 2]);

        let p = point(&vertex, &anchor, &units, true).expect("a whole vertex");

        assert!((p.lon_lat[0] - 2.35).abs() < 1e-9 && (p.lon_lat[1] - 48.85).abs() < 1e-9);
        assert!((p.height - 110.0).abs() < 1e-3, "{}", p.height);
        assert!((p.altitude - 60.0).abs() < 1e-3, "{}", p.altitude);
        assert_eq!(
            (p.classification, p.intensity, p.return_number, p.number_of_returns),
            (6, 300, 1, 2)
        );
        assert_eq!(p.rgb, Some([10, 20, 30]));
        assert_eq!(point(&vertex, &anchor, &units, false).and_then(|p| p.rgb), None);
        assert_eq!(point(&vertex[..4], &anchor, &units, true), None);

        // Nine kilometres away, at the same altitude: the ground there is 6 m under the anchor's horizontal
        let far = (geodesy::to_ecef(2.35, 48.931, 110.0) - position).as_vec3();

        vertex[..12].copy_from_slice(bytemuck::cast_slice(&far.to_array()));

        let p = point(&vertex, &anchor, &units, true).expect("a whole vertex");

        assert!((p.altitude - 60.0).abs() < 1e-2, "{}", p.altitude);
    }
}
