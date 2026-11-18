//! Geodesy of the body the map is drawn on (the Earth's WGS 84 by default): body-centered coordinates (ECEF,
//! EPSG:4978 on the Earth, the frame of 3D Tiles) to longitude, latitude and height, and the local east-north-up axes.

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
        radius: 6_378_137.0,
        flattening: 1.0 / 298.257_223_563,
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
    pub fn circumference(&self) -> f64 {
        2.0 * PI * self.radius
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

    /// Body-centered coordinates to longitude, latitude (degrees) and ellipsoidal height (m): Bowring's method,
    /// refined three times (sub-millimetre near the surface)
    #[must_use]
    pub fn from_ecef(&self, p: DVec3) -> DVec3 {
        let (a, e2) = (self.radius, self.e2());
        let lon = p.y.atan2(p.x);
        let r = p.x.hypot(p.y);
        let mut lat = p.z.atan2(r * (1.0 - e2));

        for _ in 0..3 {
            let n = a / (1.0 - e2 * lat.sin().powi(2)).sqrt();
            let h = r / lat.cos() - n;

            lat = p.z.atan2(r * (1.0 - e2 * n / (n + h)));
        }

        let n = a / (1.0 - e2 * lat.sin().powi(2)).sqrt();
        let h = if lat.cos().abs() > 1e-9 {
            r / lat.cos() - n
        } else {
            p.z.abs() - n * (1.0 - e2)
        };

        DVec3::new(lon.to_degrees(), lat.to_degrees(), h)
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
mod tests;
