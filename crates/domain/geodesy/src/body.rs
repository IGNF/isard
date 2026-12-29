//! Geodesy of the body the map is drawn on (the Earth's WGS 84 by default): body-centered coordinates (ECEF,
//! EPSG:4978 on the Earth, the frame of 3D Tiles) to longitude, latitude and height, and the local east-north-up axes.

use crate::projection::Ellipsoid;
use glam::DVec3;
use std::f64::consts::PI;

/// A celestial body: its ellipsoid of revolution (a sphere when not flattened) and the range of its relief, in metres
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// Equatorial radius (semi-major axis)
    pub radius: f64,
    /// Flattening, 0 for a sphere
    pub flattening: f64,
    /// Lowest and highest altitudes of its ground: what its relief may raise into view, below and above the
    /// ellipsoid (before exaggeration)
    pub relief: (f64, f64),
}

impl Body {
    /// The WGS 84 ellipsoid
    pub const EARTH: Self = Self {
        radius: Ellipsoid::WGS84.a,
        flattening: Ellipsoid::WGS84.f,
        // Its dry land, from the shore of the Dead Sea (-430 m) up past the summit of Everest (8849 m)
        relief: (-450.0, 8900.0),
    };
    /// The Moon's mean sphere (IAU); its relief from the floor of the South Pole-Aitken basin (-9.1 km) to the
    /// Selenean summit (10.8 km), as LOLA measures them
    pub const MOON: Self = Self {
        radius: 1_737_400.0,
        flattening: 0.0,
        relief: (-9200.0, 10_800.0),
    };
    /// Mars: the sphere of its IAU 2000 equatorial radius. Its data (Viking and MOLA mosaics, the landing sites) take
    /// planetocentric latitudes, which an ellipsoid here would read as geodetic (up to 0.33°, 20 km, apart); on the
    /// sphere both agree, and the globe is drawn as one anyway. Its relief from the floor of Hellas (-8.2 km) to the
    /// summit of Olympus Mons (21.2 km), above the areoid of MOLA
    pub const MARS: Self = Self {
        radius: 3_396_190.0,
        flattening: 0.0,
        relief: (-8300.0, 21_300.0),
    };

    /// Whether this is the Earth's ellipsoid (WGS 84), whatever the range of its relief: what Earth-only data (the
    /// French geoid) applies to
    #[must_use]
    pub fn is_earth(&self) -> bool {
        self.radius == Self::EARTH.radius && self.flattening == Self::EARTH.flattening
    }

    /// Square of the first eccentricity
    fn e2(&self) -> f64 {
        self.flattening * (2.0 - self.flattening)
    }

    /// Length of the equator (m): the width of the Web Mercator world
    #[must_use]
    pub const fn circumference(&self) -> f64 {
        2.0 * PI * self.radius
    }

    /// Its mean radius (m), (2a + b) / 3: the sphere distances are laid out on where its flattening does not count (the
    /// Earth's: 6 371 008.8 m)
    #[must_use]
    pub fn mean_radius(&self) -> f64 {
        self.radius * (1.0 - self.flattening / 3.0)
    }

    /// Metres of a degree of latitude, and of longitude at the equator: a 360th of the equator (111.32 km on the
    /// Earth, where the mean sphere gives 111.19), as Web Mercator scales its world. Turns degrees into metres over a
    /// few metres or a few kilometres, where the flattening does not matter
    #[must_use]
    pub const fn metres_per_degree(&self) -> f64 {
        self.circumference() / 360.0
    }

    /// Half the width of the Web Mercator world (m): its bounds in the body's Mercator metres (EPSG:3857 on the Earth)
    #[must_use]
    pub fn half_world(&self) -> f64 {
        PI * self.radius
    }

    /// Height of its relief over its radius, as many times the Earth's: a larger one shows from further away
    #[must_use]
    pub fn relief_scale(&self) -> f64 {
        let span = |b: &Self| (b.relief.1 - b.relief.0) / b.radius;

        span(self) / span(&Self::EARTH)
    }

    /// Longitude, latitude (degrees) and ellipsoidal height (m) to body-centered coordinates
    #[must_use]
    pub fn to_ecef(&self, lon: f64, lat: f64, h: f64) -> DVec3 {
        let (a, e2) = (self.radius, self.e2());
        let (lon, lat) = (lon.to_radians(), lat.to_radians());
        let n = a / (1.0 - e2 * lat.sin().powi(2)).sqrt();

        DVec3::new(
            (n + h) * lat.cos() * lon.cos(),
            (n + h) * lat.cos() * lon.sin(),
            (n * (1.0 - e2) + h) * lat.sin(),
        )
    }

    /// Body-centered coordinates to longitude, latitude (degrees) and ellipsoidal height (m): the latitude by
    /// three passes of the usual fixed-point iteration on N, the prime vertical's radius, written with `atan2` so that
    /// it holds on the polar axis (within 0.5 mm up to 36 000 km), ±90° on the polar axis, 0 at the center. Within
    /// about 43 km of the center, inside the ellipsoid's evolute, a place has several normals: the latitude is then not
    /// to be relied on
    #[must_use]
    pub fn from_ecef(&self, p: DVec3) -> DVec3 {
        let (a, e2) = (self.radius, self.e2());

        // Every latitude is the center's
        if p == DVec3::ZERO {
            return DVec3::new(0.0, 0.0, -a);
        }

        let lon = p.y.atan2(p.x);
        let r = p.x.hypot(p.y);
        let mut lat = p.z.atan2(r * (1.0 - e2));

        // Without a division by r nor by cos φ: both are 0 on the polar axis
        for _ in 0..3 {
            let n = a / (1.0 - e2 * lat.sin().powi(2)).sqrt();

            lat = p.z.atan2(r - e2 * n * lat.cos());
        }

        let (sin, cos) = lat.sin_cos();
        let h = r * cos + p.z * sin - a * (1.0 - e2 * sin * sin).sqrt();

        DVec3::new(lon.to_degrees(), lat.to_degrees(), h)
    }

    /// East, north and up unit vectors (body axes) at a body-centered position, without trigonometry: what places many
    /// instances at once (an i3dm's `EAST_NORTH_UP`).
    ///
    /// Up is the ellipsoid's normal at the position, `(x/a², y/a², z/b²)` normalized, the normal Cesium's
    /// `eastNorthUpToFixedFrame` uses (`Ellipsoid.geodeticSurfaceNormal`): the geodetic normal on the surface, within
    /// 6e-7 rad of `enu` at the position's longitude and latitude a kilometre above. On the polar axis, east is +Y as
    /// `enu` gives at longitude 0 (Cesium's convention). `p` must not be the body's center.
    #[must_use]
    pub fn enu_at(&self, p: DVec3) -> [DVec3; 3] {
        let b = self.radius * (1.0 - self.flattening);
        let (a2, b2) = (self.radius * self.radius, b * b);
        let up = DVec3::new(p.x / a2, p.y / a2, p.z / b2).normalize_or_zero();
        let east = DVec3::new(-p.y, p.x, 0.0).normalize_or(DVec3::Y);

        [east, up.cross(east), up]
    }
}

impl Default for Body {
    fn default() -> Self {
        Self::EARTH
    }
}

/// Longitude, latitude (degrees) and ellipsoidal height (m) to ECEF, on WGS 84
#[must_use]
pub fn to_ecef(lon: f64, lat: f64, h: f64) -> DVec3 {
    Body::EARTH.to_ecef(lon, lat, h)
}

/// ECEF to longitude, latitude (degrees) and ellipsoidal height (m), on WGS 84 (`Body::from_ecef`)
#[must_use]
pub fn from_ecef(p: DVec3) -> DVec3 {
    Body::EARTH.from_ecef(p)
}

/// East, north and up unit vectors (ECEF axes) at an ECEF position, on WGS 84 (`Body::enu_at`)
#[must_use]
pub fn enu_at(p: DVec3) -> [DVec3; 3] {
    Body::EARTH.enu_at(p)
}

/// East, north and up unit vectors (ECEF axes) at a longitude and latitude (degrees)
#[must_use]
pub fn enu(lon: f64, lat: f64) -> [DVec3; 3] {
    let (lon, lat) = (lon.to_radians(), lat.to_radians());

    [
        DVec3::new(-lon.sin(), lon.cos(), 0.0),
        DVec3::new(-lat.sin() * lon.cos(), -lat.sin() * lon.sin(), lat.cos()),
        DVec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enu_at_a_position_is_enu_at_its_place() {
        for (lon, lat, h) in [
            (3.06, 50.63, 0.0),
            (-75.6, 40.0, 1000.0),
            (120.0, -33.0, 30.0),
            (0.0, 0.0, 0.0),
        ] {
            let at = enu_at(to_ecef(lon, lat, h));

            for (a, b) in at.iter().zip(enu(lon, lat)) {
                assert!(a.angle_between(b) < 1e-6, "{lon} {lat} {h}: {a} {b}");
            }
        }
    }

    #[test]
    fn a_place_on_the_polar_axis_or_at_the_center_has_a_latitude_and_a_height() {
        let polar_radius = Body::EARTH.radius * (1.0 - Body::EARTH.flattening);

        for (z, lat, h) in [
            (polar_radius, 90.0, 0.0),
            (-polar_radius - 1000.0, -90.0, 1000.0),
            (0.0, 0.0, -Body::EARTH.radius),
        ] {
            let place = from_ecef(DVec3::new(0.0, 0.0, z));

            assert!((place - DVec3::new(0.0, lat, h)).length() < 1e-6, "{z}: {place}");
        }
    }

    #[test]
    fn enu_at_the_poles_is_enu_at_longitude_zero() {
        for lat in [90.0, -90.0] {
            let at = enu_at(to_ecef(0.0, lat, 0.0));

            for (a, b) in at.iter().zip(enu(0.0, lat)) {
                assert!(a.angle_between(b) < 1e-12, "{lat}: {a} {b}");
            }
        }
    }

    #[test]
    fn enu_at_is_right_handed_below_and_above_the_ground() {
        for h in [-100.0, 0.0, 10_000.0] {
            let [east, north, up] = enu_at(to_ecef(3.06, 50.63, h));

            assert!(east.cross(north).distance(up) < 1e-12, "{h}");
            assert!(
                (east.length() - 1.0).abs() < 1e-12 && (north.length() - 1.0).abs() < 1e-12,
                "{h}"
            );
        }
    }

    #[test]
    fn enu_at_on_a_sphere_is_enu() {
        let moon = Body::MOON;
        let at = moon.enu_at(moon.to_ecef(40.0, -20.0, 5000.0));

        for (a, b) in at.iter().zip(enu(40.0, -20.0)) {
            assert!(a.angle_between(b) < 1e-12, "{a} {b}");
        }
    }

    #[test]
    fn round_trip() {
        for (lon, lat, h) in [
            (2.424_573, 48.845_726, 65.0),
            (3.06, 50.63, 20.0),
            (-120.0, -33.0, 4000.0),
            (0.0, 89.9, 0.0),
        ] {
            let back = from_ecef(to_ecef(lon, lat, h));

            assert!((back.x - lon).abs() < 1e-9 && (back.y - lat).abs() < 1e-9, "{back}");
            assert!((back.z - h).abs() < 1e-4, "{back}");
        }
    }

    #[test]
    fn lille_rtc_center_is_where_proj_places_it() {
        // RTC_CENTER of a tile of the Lille photomesh, and where PROJ 9.8.0 places it:
        // `echo 4056896.270481 202047.449822 4900910.163548 | cct -d 9 -I +proj=cart +ellps=WGS84`
        let g = from_ecef(DVec3::new(4_056_896.270_481, 202_047.449_822, 4_900_910.163_548));

        // Within the round trip's tolerances: a tenth of a millimetre
        assert!(
            (g.x - 2.851_171_986).abs() < 1e-9 && (g.y - 50.536_677_278).abs() < 1e-9,
            "{g}"
        );
        assert!((g.z + 47.348_922).abs() < 1e-4, "{g}");
    }

    #[test]
    fn up_is_the_ellipsoid_normal() {
        let [east, north, up] = enu(3.06, 50.63);
        let p = to_ecef(3.06, 50.63, 0.0);
        let q = to_ecef(3.06, 50.63, 100.0);

        assert!(((q - p).normalize() - up).length() < 1e-9);
        assert!(east.dot(north).abs() < 1e-12 && east.dot(up).abs() < 1e-12);
    }

    #[test]
    fn east_north_up_is_a_right_handed_orthonormal_frame_everywhere() {
        // Paris, the southern hemisphere, both poles, both sides of the antimeridian, the equator on the prime meridian
        for (lon, lat) in [
            (2.35, 48.85),
            (-70.6, -33.4),
            (0.0, 90.0),
            (45.0, -90.0),
            (179.999, 10.0),
            (-179.999, 10.0),
            (180.0, -60.0),
            (0.0, 0.0),
        ] {
            let [east, north, up] = enu(lon, lat);

            for axis in [east, north, up] {
                assert!(
                    (axis.length() - 1.0).abs() < 1e-12,
                    "({lon}, {lat}): {axis} is not a unit vector"
                );
            }
            assert!(
                east.dot(north).abs() < 1e-12,
                "({lon}, {lat}): east and north not at right angles"
            );
            assert!(
                east.dot(up).abs() < 1e-12,
                "({lon}, {lat}): east and up not at right angles"
            );
            assert!(
                north.dot(up).abs() < 1e-12,
                "({lon}, {lat}): north and up not at right angles"
            );
            assert!(
                (east.cross(north) - up).length() < 1e-12,
                "({lon}, {lat}): east × north is not up"
            );
        }
    }

    #[test]
    fn the_earth_is_wgs84() {
        assert_eq!(Body::default(), Body::EARTH);
        assert_eq!(Body::EARTH.radius, 6_378_137.0);
        assert!(Body::EARTH.is_earth() && !Body::MOON.is_earth() && !Body::MARS.is_earth());

        let regional = Body {
            relief: (-10.0, 1000.0),
            ..Body::EARTH
        };

        assert!(regional.is_earth());
        assert_eq!(Body::EARTH.to_ecef(3.06, 50.63, 20.0), to_ecef(3.06, 50.63, 20.0));

        // The pole: the semi-minor axis
        let pole = Body::EARTH.to_ecef(0.0, 90.0, 0.0);

        assert!((pole.z - 6_356_752.314_245).abs() < 1e-3, "{pole}");
        assert!((Body::EARTH.circumference() - 40_075_016.686).abs() < 1e-3);
        // The bounds of EPSG:3857, to the last bit
        assert_eq!(Body::EARTH.half_world(), 20_037_508.342_789_244);
        assert_eq!(Body::EARTH.relief_scale(), 1.0);
    }

    #[test]
    fn relief_follows_the_body() {
        // The Moon and Mars: some 20 to 30 km of relief, 8 and 6 times the Earth's for their size
        for (body, deepest, highest, scale) in [
            (Body::MOON, -9126.0, 10_767.0, 7.85),
            (Body::MARS, -8201.0, 21_241.0, 5.95),
        ] {
            assert!(body.relief.0 < deepest && body.relief.1 > highest, "{body:?}");
            assert!((body.relief_scale() - scale).abs() < 0.1, "{}", body.relief_scale());
        }
        assert!((Body::MOON.half_world() * 2.0 - Body::MOON.circumference()).abs() < 1e-6);
    }

    #[test]
    fn the_moon_is_a_sphere() {
        let moon = Body::MOON;

        for (lon, lat, h) in [
            (23.473, 0.674, 0.0),
            (-3.6, 26.1, 500.0),
            (180.0, -89.9, -2000.0),
            (0.0, 90.0, 0.0),
        ] {
            let p = moon.to_ecef(lon, lat, h);

            assert!((p.length() - (1_737_400.0 + h)).abs() < 1e-6, "{p}");

            let back = moon.from_ecef(p);

            assert!((back.y - lat).abs() < 1e-9 && (back.z - h).abs() < 1e-6, "{back}");

            if lat.abs() < 90.0 {
                assert!(
                    ((back.x - lon + 540.0).rem_euclid(360.0) - 180.0).abs() < 1e-9,
                    "{back}"
                );
            }
        }
        assert!((moon.circumference() - 10_916_406.152).abs() < 1e-3);
    }

    #[test]
    fn mars_latitudes_are_planetocentric() {
        let mars = Body::MARS;

        assert_eq!(mars.radius, 3_396_190.0);
        assert!((mars.circumference() - 21_338_891.108).abs() < 1e-3);

        // Gale crater: on the sphere, the latitude is the angle from the equatorial plane seen from the center
        let (lon, lat) = (137.44_f64, -4.59_f64);
        let p = mars.to_ecef(lon, lat, -4500.0);

        assert!((p.z.atan2(p.x.hypot(p.y)).to_degrees() - lat).abs() < 1e-12, "{p}");
        assert!((p.length() - (3_396_190.0 - 4500.0)).abs() < 1e-6, "{p}");

        let back = mars.from_ecef(p);

        assert!((back.x - lon).abs() < 1e-9 && (back.y - lat).abs() < 1e-9 && (back.z + 4500.0).abs() < 1e-6);
    }
}
