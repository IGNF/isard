//! The bounding volumes of 3D tiles (sphere, oriented box, region), read into the bounding sphere and the oriented box a
//! traversal measures a tile by; the subdivision of a box or region for implicit tiling (`super::implicit`).

use super::implicit::Coord;
use super::tileset::VolumeJson;
use glam::{DMat4, DVec3};
use isard_geodesy::body::{self as geodesy, Body};
use isard_geodesy::crs::longitude_near;
use isard_map::camera::volumes::{OrientedBox, Volume as Measured};
use std::f64::consts::TAU;

/// Longest half-axis (metres) of a box the traversal measures a tile by: the view's map at the box's center, linear,
/// strays from the projection past some kilometres (`View::enu_matrix`); a larger tile is measured by its sphere alone
const BOX_REACH: f64 = 10_000.0;

/// The oriented box of `center` and half-axes `axes` (ECEF), in the east-north-up frame at its center: what the
/// traversal culls and measures a tile by, far tighter than its sphere for a flat tile (a city's, a kilometre wide and
/// tens of metres high: its sphere reaches 500 m over the ground, and the camera above it meets it hundreds of metres
/// too soon). None past `BOX_REACH`, or not finite
fn oriented_box(center: DVec3, axes: [DVec3; 3]) -> Option<OrientedBox> {
    let geodetic = geodesy::from_ecef(center);
    let [east, north, up] = geodesy::enu(geodetic.x, geodetic.y);
    let axes = axes.map(|a| DVec3::new(a.dot(east), a.dot(north), a.dot(up)));

    (geodetic.is_finite() && axes.iter().all(|a| a.is_finite() && a.length() <= BOX_REACH))
        .then_some(OrientedBox { center: geodetic, axes })
}

/// The largest scale of a tile's transform, along one of its axes: its geometric error's, and its sphere's radius's
pub(super) fn largest_scale(transform: &DMat4) -> f64 {
    [transform.x_axis, transform.y_axis, transform.z_axis]
        .map(|axis| axis.truncate().length())
        .into_iter()
        .fold(0.0, f64::max)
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
        let scale = largest_scale(transform);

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

    /// Oriented box, but for a sphere, or a box past `BOX_REACH`
    pub(super) fn oriented(&self, transform: &DMat4) -> Option<OrientedBox> {
        match *self {
            Self::Sphere(_) => None,
            Self::Box(b) => {
                let axis = |k: usize| DVec3::new(b[k], b[k + 1], b[k + 2]);

                oriented_box(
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

                oriented_box(
                    origin + east * mid.x + north * mid.y + up * mid.z,
                    [east * half.x, north * half.y, up * half.z],
                )
            }
        }
    }

    /// As a view measures it, without an error of its own (a `viewerRequestVolume`)
    pub(super) fn measured(&self, transform: &DMat4) -> Result<Measured, String> {
        let (center, radius) = self.sphere(transform)?;

        Ok(Measured {
            on_ground: false,
            center: geodesy::from_ecef(center),
            radius,
            error: 0.0,
            oriented: self.oriented(transform),
        })
    }

    /// The ground under it: west, south, east, north (degrees) about a box's eight corners or a region's own bounds,
    /// about its sphere for a sphere (`center`, ECEF, and `radius`: its radius as degrees at its latitude). A tileset's
    /// coverage (`Tiles3dSource::coverage`): a département's box of the IGN's Bâtiments 3D, too large for `oriented`,
    /// is kept tight (its sphere's box would spill over its neighbours). Across the antimeridian, its east is past 180
    /// (or its west before -180)
    pub(super) fn ground(&self, transform: &DMat4, center: DVec3, radius: f64) -> [f64; 4] {
        match *self {
            Self::Region([west, south, east, north, ..]) => {
                [west, south, eastward(west, east), north].map(f64::to_degrees)
            }
            Self::Box(b) => {
                let axis = |k: usize| DVec3::new(b[k], b[k + 1], b[k + 2]);
                let middle = geodesy::from_ecef(center).x;
                let mut ground = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];

                for i in [-1.0, 1.0] {
                    for j in [-1.0, 1.0] {
                        for k in [-1.0, 1.0] {
                            let corner = axis(0) + axis(3) * i + axis(6) * j + axis(9) * k;
                            let at = geodesy::from_ecef(transform.transform_point3(corner));
                            let lon = longitude_near(at.x, middle);

                            ground = [
                                ground[0].min(lon),
                                ground[1].min(at.y),
                                ground[2].max(lon),
                                ground[3].max(at.y),
                            ];
                        }
                    }
                }

                ground
            }
            Self::Sphere(_) => {
                let at = geodesy::from_ecef(center);
                let dlat = radius / Body::EARTH.metres_per_degree();
                let dlon = dlat / at.y.to_radians().cos().max(1e-6);

                [at.x - dlon, at.y - dlat, at.x + dlon, at.y + dlat]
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
                let east = eastward(west, east);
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

/// The eastern longitude (radians) of a region going east from `west`: past 180° where the region crosses the
/// antimeridian (its east then written smaller than its west)
fn eastward(west: f64, east: f64) -> f64 {
    if east < west { east + TAU } else { east }
}

/// The middle of a region (radians and metres, ECEF), and its east-north-up axes there
fn region_middle([west, south, east, north, low, high]: [f64; 6]) -> (DVec3, [DVec3; 3]) {
    let east = eastward(west, east);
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
    let east = eastward(west, east);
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
mod tests {
    use super::*;

    #[test]
    fn a_region_box_holds_the_region_and_is_flat() {
        // 0.12° by 0.1° at 50.6° N, 0 to 200 m: some 8.5 by 11 km, its box as high as the region plus the ellipsoid's
        // bulge across it (a few metres), its sphere 7 km round
        let [w, s, e, n] = [3.0f64, 50.58, 3.12, 50.68].map(f64::to_radians);
        let region = [w, s, e, n, 0.0, 200.0];
        let b = Volume::Region(region).oriented(&DMat4::IDENTITY).unwrap();
        let center = geodesy::to_ecef(b.center.x, b.center.y, b.center.z);
        let [east, north, up] = geodesy::enu(b.center.x, b.center.y);
        let local = |p: DVec3| {
            let d = p - center;

            DVec3::new(d.dot(east), d.dot(north), d.dot(up))
        };

        assert!(
            region_samples(region)
                .into_iter()
                .map(local)
                .all(|p| b.axes.iter().all(|a| p.dot(*a).abs() <= a.length_squared() + 1e-3))
        );
        assert!(
            b.axes[2].length() < 110.0 && b.axes[0].length() > 4000.0 && b.axes[1].length() > 5000.0,
            "{b:?}"
        );
        // A box a country wide is measured by its sphere alone
        assert!(
            Volume::Region([0.0, 0.8, 0.2, 0.9, 0.0, 10.0])
                .oriented(&DMat4::IDENTITY)
                .is_none()
        );
    }

    #[test]
    fn the_ground_of_a_volume_across_the_antimeridian_is_its_own_not_the_whole_parallel() {
        // Taveuni, Fiji: 179.8° E to 179.8° W, given as a region then as a box about it
        let [w, s, e, n] = [179.8f64, -17.0, -179.8, -16.7].map(f64::to_radians);
        let region = Volume::Region([w, s, e, n, 0.0, 1241.0]);
        let c = geodesy::to_ecef(180.0, -16.85, 600.0);
        let [east, north, up] = geodesy::enu(180.0, -16.85);
        let (x, y, z) = (east * 21_000.0, north * 16_000.0, up * 700.0);
        let box_ = Volume::Box([c.x, c.y, c.z, x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z]);

        for volume in [region, box_] {
            let (center, radius) = volume.sphere(&DMat4::IDENTITY).unwrap();
            let [west, _, east, _] = volume.ground(&DMat4::IDENTITY, center, radius);

            assert!((east - west - 0.4).abs() < 0.02, "{west} to {east}");
        }
    }

    #[test]
    fn region_and_box_volumes_bound_their_tiles() {
        let (w, s, e, n) = (
            3.0f64.to_radians(),
            50.58f64.to_radians(),
            3.12f64.to_radians(),
            50.68f64.to_radians(),
        );
        let region = Volume::Region([w, s, e, n, 0.0, 200.0]);
        let (center, radius) = region.sphere(&DMat4::IDENTITY).unwrap();

        for lon in [w, e] {
            for lat in [s, n] {
                for h in [0.0, 200.0] {
                    let p = geodesy::to_ecef(lon.to_degrees(), lat.to_degrees(), h);

                    assert!(p.distance(center) <= radius + 1e-6);
                }
            }
        }
        assert!(radius < 7000.0, "{radius}");

        // A box 2 km × 2 km × 100 m, moved by its transform
        let c = geodesy::to_ecef(3.06, 50.63, 0.0);
        let [east, north, up] = geodesy::enu(3.06, 50.63);
        let (x, y, z) = (east * 1000.0, north * 1000.0, up * 50.0);
        let b = Volume::Box([0.0, 0.0, 0.0, x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z]);
        let (center, radius) = b.sphere(&DMat4::from_translation(c)).unwrap();

        assert!(center.distance(c) < 1e-6 && (radius - (2e6f64 + 2500.0).sqrt()).abs() < 1e-6);

        // Implicit subdivision: the quadtree tile (1, 1, 0) is the east-south quarter
        let Volume::Box(q) = b.subdivide(
            Coord {
                level: 1,
                x: 1,
                y: 0,
                z: 0,
            },
            false,
        ) else {
            panic!()
        };
        let qc = DVec3::new(q[0], q[1], q[2]);

        assert!((qc - (x * 0.5 - y * 0.5)).length() < 1e-9);
        assert!((DVec3::new(q[3], q[4], q[5]) - x * 0.5).length() < 1e-9);
        assert!(
            (DVec3::new(q[9], q[10], q[11]) - z).length() < 1e-9,
            "z kept by a quadtree"
        );

        let Volume::Region(r) = region.subdivide(
            Coord {
                level: 2,
                x: 3,
                y: 0,
                z: 1,
            },
            true,
        ) else {
            panic!()
        };

        assert!(
            (r[0] - (w + (e - w) * 0.75)).abs() < 1e-12 && (r[4] - 50.0).abs() < 1e-9 && (r[5] - 100.0).abs() < 1e-9
        );
        // Bad volumes are errors, not NaN spheres
        assert!(
            Volume::Sphere([f64::NAN, 0.0, 0.0, 1.0])
                .sphere(&DMat4::IDENTITY)
                .is_err()
        );
    }
}
