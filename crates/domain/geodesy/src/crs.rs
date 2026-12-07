//! The coordinate reference systems built in, by EPSG code or name, as the SDK's `data/crs.ts` knows them: longitudes
//! and latitudes (EPSG:4326, and the geographic ETRS89 and RGF93: 4258, 4171), Web Mercator (3857) and the projections
//! of `projection`. WGS 84, ETRS89 and RGF93 are taken as one datum: they differ by less than a metre.

use crate::projection::Projection;
use glam::{DVec2, DVec3};
use std::f64::consts::PI;

/// The sphere of Web Mercator (EPSG:3857): WGS 84's semi-major axis (metres)
pub const WEB_MERCATOR_RADIUS: f64 = 6_378_137.0;

/// The Web Mercator world's width (metres): its sphere's equator, 2π × `WEB_MERCATOR_RADIUS`
pub const WEB_MERCATOR_WORLD: f64 = 2.0 * PI * WEB_MERCATOR_RADIUS;

/// Metres on the ground per unit of Web Mercator in [0, 1] (the world's width 1, y towards the south) at the row `y`:
/// the circumference of its latitude's parallel (a roof's slopes, a tile's cells run in metres)
#[must_use]
pub fn web_mercator_metres_at(y: f64) -> f64 {
    WEB_MERCATOR_WORLD * (PI * (1.0 - 2.0 * y)).sinh().atan().cos()
}

/// The latitude where Web Mercator's square map ends (degrees): atan(sinh(π)), its northing there as far as its easting
/// at the antimeridian; past it the poles do not project
pub const WEB_MERCATOR_MAX_LATITUDE: f64 = 85.051_128_779_806_59;

/// Longitude and latitude (degrees) to Mercator coordinates in [0, 1], y towards the south
#[must_use]
pub fn mercator(lon: f64, lat: f64) -> DVec2 {
    let lat = lat
        .clamp(-WEB_MERCATOR_MAX_LATITUDE, WEB_MERCATOR_MAX_LATITUDE)
        .to_radians();

    DVec2::new(
        (lon + 180.0) / 360.0,
        0.5 - (PI / 4.0 + lat / 2.0).tan().ln() / (2.0 * PI),
    )
}

/// Mercator coordinates in [0, 1] to longitude and latitude (degrees)
#[must_use]
pub fn lon_lat(m: DVec2) -> DVec2 {
    let lat = (PI * (1.0 - 2.0 * m.y)).sinh().atan().to_degrees();

    DVec2::new(m.x * 360.0 - 180.0, lat)
}

/// Unit vector from the body's center (x: lon 0 lat 0, y: lon 90° E, z: north pole) of a Mercator point
#[must_use]
pub fn unit(m: DVec2) -> DVec3 {
    let lon = m.x * 2.0 * PI - PI;
    let lat = (PI * (1.0 - 2.0 * m.y)).sinh().atan();

    DVec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin())
}

/// A CRS built in
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Crs {
    /// Longitudes and latitudes (degrees)
    Geographic,
    /// Web Mercator in metres (EPSG:3857), on the sphere of WGS 84's semi-major axis
    WebMercator,
    /// A projection (metres)
    Projected(Projection),
}

/// The EPSG code of a CRS name: `EPSG:2154`, `urn:ogc:def:crs:EPSG::2154`, `urn:ogc:def:crs:EPSG:6.3:2154`,
/// `http://www.opengis.net/def/crs/EPSG/0/2154`; `CRS:84`, `OGC:CRS84` and the IGN's `IGNF:WGS84G` are 4326, its
/// `IGNF:LAMB93` 2154, the old names of Web Mercator 3857 (as `epsgCode` in `data/crs.ts`). None for another name
#[must_use]
pub fn epsg_code(name: &str) -> Option<u32> {
    // On bytes, without a slice that could fail (the geodesy module then carries no panic's message)
    let n: Vec<u8> = name.trim().bytes().map(|b| b.to_ascii_uppercase()).collect();
    let n = n.as_slice();

    if n.ends_with(b"CRS84") || n.ends_with(b"CRS:84") || n == b"IGNF:WGS84G" {
        return Some(4326);
    }
    if n == b"IGNF:LAMB93" {
        return Some(2154);
    }

    // As /EPSG(?::+|\/)(?:[\d.]+[:/]+)?(\d+)$/: separators, a version maybe, the code
    let after = n.windows(4).position(|w| w == b"EPSG")? + 4;
    let rest = n.get(after..)?;
    let rest = match rest.first()? {
        b':' => rest.get(rest.iter().take_while(|&&b| b == b':').count()..)?,
        b'/' => rest.get(1..)?,
        _ => return None,
    };
    let separator = |b: &u8| *b == b':' || *b == b'/';
    let cut = rest.iter().rposition(separator).map_or(0, |at| at + 1);
    let (head, digits) = (rest.get(..cut)?, rest.get(cut..)?);
    let version = head
        .iter()
        .rposition(|b| !separator(b))
        .and_then(|end| head.get(..=end))
        .unwrap_or(&[]);

    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if !head.is_empty() && (version.is_empty() || !version.iter().all(|b| b.is_ascii_digit() || *b == b'.')) {
        return None;
    }

    let code = digits
        .iter()
        .try_fold(0u32, |code, &b| code.checked_mul(10)?.checked_add(u32::from(b - b'0')))?;

    Some(if matches!(code, 900_913 | 3785 | 102_100 | 102_113) {
        3857
    } else {
        code
    })
}

/// The area of use of an EPSG code, as the EPSG registry gives it: `[west, south, east, north]` in degrees, where the
/// CRS is meant to be used (a CRS grid stays in it). Lambert-93's (EPSG area 1096: mainland France and Corsica, onshore
/// and offshore); None for another code
#[must_use]
pub fn area_of_use(code: u32) -> Option<[f64; 4]> {
    match code {
        2154 => Some([-9.86, 41.15, 10.38, 51.56]),
        _ => None,
    }
}

impl Crs {
    /// The CRS of an EPSG code; None if not built in
    #[must_use]
    pub fn from_epsg(code: u32) -> Option<Self> {
        match code {
            4326 | 4258 | 4171 => Some(Self::Geographic),
            3857 => Some(Self::WebMercator),
            _ => Projection::from_epsg(code).map(Self::Projected),
        }
    }

    /// The CRS of a name (`epsg_code`); None if not built in
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        epsg_code(name).and_then(Self::from_epsg)
    }

    /// The EPSG code of the built-in CRS it is, if any: 4326 for longitudes and latitudes, else the first code of
    /// EPSG's range (1024 to 32767) whose CRS it is. A CRS read from a proj4 definition or a WKT is so named
    #[must_use]
    pub fn built_in_code(&self) -> Option<u32> {
        if self.is_geographic() {
            return Some(4326);
        }

        (1024..=32_767).find(|&code| Self::from_epsg(code).as_ref() == Some(self))
    }

    /// Its coordinates (x east, y north) of a longitude and latitude (degrees)
    #[must_use]
    pub fn forward(&self, lon: f64, lat: f64) -> DVec2 {
        match self {
            Self::Geographic => DVec2::new(lon, lat),
            Self::WebMercator => DVec2::new(
                WEB_MERCATOR_RADIUS * lon.to_radians(),
                WEB_MERCATOR_RADIUS * (PI / 4.0 + lat.to_radians() / 2.0).tan().ln(),
            ),
            Self::Projected(p) => p.forward(lon, lat),
        }
    }

    /// Longitude and latitude (degrees) of its coordinates
    #[must_use]
    pub fn inverse(&self, p: DVec2) -> DVec2 {
        match self {
            Self::Geographic => p,
            Self::WebMercator => DVec2::new(
                (p.x / WEB_MERCATOR_RADIUS).to_degrees(),
                (2.0 * (p.y / WEB_MERCATOR_RADIUS).exp().atan() - PI / 2.0).to_degrees(),
            ),
            Self::Projected(projection) => projection.inverse(p),
        }
    }

    /// Longitudes and latitudes (degrees) to its coordinates, in place: an array of points in one call (the
    /// geodesy module's `forwardMany`). The loop is written here, in the crate of the projections, so that the
    /// compiler puts `forward` inside it; written in the module's crate, it called `forward` once a point and Web
    /// Mercator was 14% slower
    pub fn forward_many(&self, points: &mut [[f64; 2]]) {
        for p in points {
            *p = self.forward(p[0], p[1]).to_array();
        }
    }

    /// Its coordinates to longitudes and latitudes (degrees), in place (`forward_many`'s inverse)
    pub fn inverse_many(&self, points: &mut [[f64; 2]]) {
        for p in points {
            *p = self.inverse(DVec2::from_array(*p)).to_array();
        }
    }

    /// The meridians' convergence at a longitude and latitude (degrees in; radians out, the grid's north clockwise
    /// from the true north): 0 but for a projection
    #[must_use]
    pub fn convergence(&self, lon: f64, lat: f64) -> f64 {
        match self {
            Self::Geographic | Self::WebMercator => 0.0,
            Self::Projected(p) => p.convergence_and_scale(lon, lat).0,
        }
    }

    /// Whether it is longitudes and latitudes
    #[must_use]
    pub fn is_geographic(&self) -> bool {
        *self == Self::Geographic
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_metres_per_mercator_unit_are_the_equator_s_halved_at_60_degrees() {
        assert!((web_mercator_metres_at(0.5) - 40_075_016.686).abs() < 1e-3);
        // 60° north: y = (1 - ln(tan(π/4 + π/6)) / π) / 2
        let y = (1.0 - (PI / 4.0 + PI / 6.0).tan().ln() / PI) / 2.0;

        assert!((web_mercator_metres_at(y) / web_mercator_metres_at(0.5) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn names_to_codes() {
        for (name, code) in [
            ("EPSG:2154", Some(2154)),
            (" epsg:3949 ", Some(3949)),
            ("urn:ogc:def:crs:EPSG::2154", Some(2154)),
            ("urn:ogc:def:crs:EPSG:6.3:32631", Some(32631)),
            ("http://www.opengis.net/def/crs/EPSG/0/5490", Some(5490)),
            ("CRS:84", Some(4326)),
            ("urn:ogc:def:crs:OGC:1.3:CRS84", Some(4326)),
            ("IGNF:LAMB93", Some(2154)),
            ("EPSG:900913", Some(3857)),
            ("EPSG2154", None),
            ("IGNF:LAMBE", None),
            ("EPSG:", None),
            ("EPSG:foo:2154", None),
            ("EPSG:2154x", None),
            ("EPSG/0/2154", Some(2154)),
        ] {
            assert_eq!(epsg_code(name), code, "{name}");
        }
    }

    #[test]
    fn built_in_and_back() {
        for (code, lon, lat) in [
            (4326, 2.35, 48.85),
            (3857, 2.35, 48.85),
            (2154, 2.35, 48.85),
            (2975, 55.45, -20.88),
        ] {
            let crs = Crs::from_epsg(code).unwrap();
            let back = crs.inverse(crs.forward(lon, lat));

            assert!((back - DVec2::new(lon, lat)).length() < 1e-9, "{code} {back}");

            // The arrays the same, point by point
            let mut points = [[lon, lat], [lon + 1.0, lat - 1.0]];

            crs.forward_many(&mut points);
            assert_eq!(points[1], crs.forward(lon + 1.0, lat - 1.0).to_array(), "{code}");
            crs.inverse_many(&mut points);
            assert!(
                (DVec2::from_array(points[0]) - DVec2::new(lon, lat)).length() < 1e-9,
                "{code}"
            );
        }

        // Web Mercator's metres: the antimeridian half the world's width
        let x = Crs::WebMercator.forward(180.0, 0.0).x;

        assert!((x - PI * WEB_MERCATOR_RADIUS).abs() < 1e-6, "{x}");
        assert!(Crs::from_name("EPSG:27572").is_none());
        assert!(Crs::from_name("CRS:84").unwrap().is_geographic());
        assert_eq!(Crs::Geographic.convergence(10.0, 45.0), 0.0);
    }

    #[test]
    fn lambert_93_area_of_use_holds_paris_and_corsica() {
        let [west, south, east, north] = area_of_use(2154).unwrap();

        for (lon, lat) in [(2.35, 48.85), (9.45, 42.15), (-4.49, 48.39)] {
            assert!(west < lon && lon < east && south < lat && lat < north, "{lon} {lat}");
        }
        assert_eq!(area_of_use(3857), None);
    }
}
