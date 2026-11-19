//! The bounding volumes of tiles (sphere, oriented box, region), the bounding sphere and the oriented box the traversal
//! uses; the subdivision of a box or region for implicit tiling.

use super::implicit::Coord;
use super::json::VolumeJson;
use glam::{DMat4, DVec3};
use isard_geodesy::body as geodesy;
use std::f64::consts::TAU;

/// Longest half-axis (metres) of a box the traversal measures a tile by: the view's map at the box's center, linear,
/// strays from the projection past some kilometres (`View::enu_matrix`); a larger tile is measured by its sphere alone
const BOX_REACH: f64 = 10_000.0;

/// An oriented box bounding a tile, in the east-north-up frame at its center: what the traversal culls and measures it
/// by, far tighter than its sphere for a flat tile (a city's, a kilometre wide and tens of metres high: its sphere
/// reaches 500 m over the ground, and the camera above it meets it hundreds of metres too soon)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    /// Longitude, latitude (degrees) and height (metres) of its center
    pub geodetic: DVec3,
    /// Its half-axes, in metres east, north and up at its center
    pub axes: [DVec3; 3],
}

impl Bounds {
    /// The box of `center` and half-axes `axes` (ECEF); None past `BOX_REACH`, or not finite
    fn around(center: DVec3, axes: [DVec3; 3]) -> Option<Self> {
        let geodetic = geodesy::from_ecef(center);
        let [east, north, up] = geodesy::enu(geodetic.x, geodetic.y);
        let axes = axes.map(|a| DVec3::new(a.dot(east), a.dot(north), a.dot(up)));

        (geodetic.is_finite() && axes.iter().all(|a| a.is_finite() && a.length() <= BOX_REACH))
            .then_some(Self { geodetic, axes })
    }
}

/// A bounding volume as the tileset gives it
#[derive(Clone, Copy, Debug)]
pub(super) enum Volume {
    /// Center x, y, z and radius, in the tile's frame (metres)
    Sphere([f64; 4]),
    /// Center then three half-axes, in the tile's frame (metres)
    Box([f64; 12]),
    /// Radians and metres, in ECEF already
    Region([f64; 6]),
}

impl Volume {
    /// The volume given (sphere first, then box, then region), an error without any
    pub(super) fn parse(volume: &VolumeJson) -> Result<Self, String> {
        match (volume.sphere, volume.oriented_box, volume.region) {
            (Some(s), _, _) => Ok(Self::Sphere(s)),
            (_, Some(b), _) => Ok(Self::Box(b)),
            (_, _, Some(r)) => Ok(Self::Region(r)),
            _ => Err("bounding volume without sphere, box or region".into()),
        }
    }

    /// Bounding sphere (ECEF)
    pub(super) fn sphere(&self, transform: &DMat4) -> Result<(DVec3, f64), String> {
        let scale = transform
            .x_axis
            .truncate()
            .length()
            .max(transform.y_axis.truncate().length())
            .max(transform.z_axis.truncate().length());

        let (center, radius) = match *self {
            Self::Sphere([x, y, z, r]) => (transform.transform_point3(DVec3::new(x, y, z)), r * scale),
            Self::Box(b) => {
                let half_diagonal_squared = DVec3::new(b[3], b[4], b[5]).length_squared()
                    + DVec3::new(b[6], b[7], b[8]).length_squared()
                    + DVec3::new(b[9], b[10], b[11]).length_squared();

                (
                    transform.transform_point3(DVec3::new(b[0], b[1], b[2])),
                    half_diagonal_squared.sqrt() * scale,
                )
            }
            Self::Region(region) => {
                // Regions are in ECEF already (no transform)
                let (center, _) = region_middle(region);

                (
                    center,
                    region_samples(region)
                        .iter()
                        .map(|p| p.distance(center))
                        .fold(0.0, f64::max),
                )
            }
        };

        if center.is_finite() && radius.is_finite() && radius >= 0.0 {
            Ok((center, radius))
        } else {
            Err("bad bounding volume".into())
        }
    }

    /// Oriented box (`Bounds`), but for a sphere, or a box past `BOX_REACH`
    pub(super) fn oriented(&self, transform: &DMat4) -> Option<Bounds> {
        match *self {
            Self::Sphere(_) => None,
            Self::Box(b) => {
                let axis = |k: usize| DVec3::new(b[k], b[k + 1], b[k + 2]);

                Bounds::around(
                    transform.transform_point3(axis(0)),
                    [3, 6, 9].map(|k| transform.transform_vector3(axis(k))),
                )
            }
            Self::Region(region) => {
                // Its samples in the east-north-up frame at its middle: their extent along each axis
                let (origin, [east, north, up]) = region_middle(region);
                let (mut min, mut max) = (DVec3::INFINITY, DVec3::NEG_INFINITY);

                for p in region_samples(region) {
                    let d = p - origin;
                    let local = DVec3::new(d.dot(east), d.dot(north), d.dot(up));

                    (min, max) = (min.min(local), max.max(local));
                }
                let (mid, half) = ((min + max) / 2.0, (max - min) / 2.0);

                Bounds::around(
                    origin + east * mid.x + north * mid.y + up * mid.z,
                    [east * half.x, north * half.y, up * half.z],
                )
            }
        }
    }

    /// Volume of the implicit tile `t` of a root volume (box or region), halved along x and y (and z for an octree)
    /// at each level
    pub(super) fn subdivide(&self, t: Coord, octree: bool) -> Self {
        // Tiles per axis at this level
        let divisions = f64::from(t.level).exp2();
        // Center of index `i` along a halved axis, in -1..1
        let center_of = |i: u32| (2.0 * f64::from(i) + 1.0) / divisions - 1.0;

        match *self {
            Self::Box(b) => {
                let axis = |k: usize| DVec3::new(b[k], b[k + 1], b[k + 2]);
                let (x, y, z) = (axis(3), axis(6), axis(9));
                let c = axis(0)
                    + x * center_of(t.x)
                    + y * center_of(t.y)
                    + if octree { z * center_of(t.z) } else { DVec3::ZERO };
                let z = if octree { z / divisions } else { z };
                let (x, y) = (x / divisions, y / divisions);

                Self::Box([c.x, c.y, c.z, x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z])
            }
            Self::Region([west, south, east, north, low, high]) => {
                let east = if east < west { east + TAU } else { east };
                let part = |lo: f64, hi: f64, i: u32| {
                    let step = (hi - lo) / divisions;

                    (lo + step * f64::from(i), lo + step * (f64::from(i) + 1.0))
                };
                let (w, e) = part(west, east, t.x);
                let (s, n) = part(south, north, t.y);
                let (l, h) = if octree { part(low, high, t.z) } else { (low, high) };

                Self::Region([w, s, e, n, l, h])
            }
            Self::Sphere(_) => *self,
        }
    }
}

/// The middle of a region (radians and metres, ECEF), and its east-north-up axes there
fn region_middle([west, south, east, north, low, high]: [f64; 6]) -> (DVec3, [DVec3; 3]) {
    let east = if east < west { east + TAU } else { east };
    let (lon, lat) = (
        f64::midpoint(west, east).to_degrees(),
        f64::midpoint(south, north).to_degrees(),
    );

    (
        geodesy::to_ecef(lon, lat, f64::midpoint(low, high)),
        geodesy::enu(lon, lat),
    )
}

/// Points of a region's curved box (ECEF): a 5 × 5 grid of its longitudes and latitudes at its bottom and top (in
/// loops: chained iterators unrolled into kilobytes of the engine's module)
fn region_samples([west, south, east, north, low, high]: [f64; 6]) -> Vec<DVec3> {
    let east = if east < west { east + TAU } else { east };
    let mut points = Vec::with_capacity(50);

    for i in 0..=4 {
        let lon = (west + (east - west) * f64::from(i) / 4.0).to_degrees();

        for j in 0..=4 {
            let lat = (south + (north - south) * f64::from(j) / 4.0).to_degrees();

            points.push(geodesy::to_ecef(lon, lat, low));
            points.push(geodesy::to_ecef(lon, lat, high));
        }
    }

    points
}

#[cfg(test)]
mod tests;
