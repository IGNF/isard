//! The coordinate reference systems built in, by EPSG code or name, as the SDK knows them (`getCrs`): longitudes
//! and latitudes (EPSG:4326, and the geographic ETRS89 and RGF93: 4258, 4171, 9777, 9782), Web Mercator (3857) and the
//! projections of `projection`. WGS 84, ETRS89 and RGF93 are taken as one datum: they
//! differ by less than a metre (about 0.95 m in 2026; ETRS89 follows the Eurasian plate, some 2.5 cm a year, so they
//! will be a metre apart around 2029).

use crate::projection::{Conic, Ellipsoid, Projection, Transverse};
use glam::{DVec2, DVec3};
use std::f64::consts::PI;

/// The sphere of Web Mercator (EPSG:3857): WGS 84's semi-major axis (metres)
pub const WEB_MERCATOR_RADIUS: f64 = Ellipsoid::WGS84.a;

/// The Web Mercator world's width (metres): its sphere's equator, 2π × `WEB_MERCATOR_RADIUS`
pub const WEB_MERCATOR_WORLD: f64 = 2.0 * PI * WEB_MERCATOR_RADIUS;

/// Metres on the ground per unit of Web Mercator in [0, 1] (the world's width 1, y towards the south) at the row `y`:
/// the circumference of its latitude's parallel (a roof's slopes, a tile's cells run in metres)
#[must_use]
pub fn web_mercator_metres_at(y: f64) -> f64 {
    WEB_MERCATOR_WORLD * mercator_latitude(y).cos()
}

/// The latitude (radians) of the row `y` of Web Mercator in [0, 1], y towards the south
#[inline]
#[must_use]
pub fn mercator_latitude(y: f64) -> f64 {
    (PI * (1.0 - 2.0 * y)).sinh().atan()
}

/// The latitude where Web Mercator's square map ends (degrees): atan(sinh(π)), its northing there as far as its easting
/// at the antimeridian; past it the poles do not project
pub const WEB_MERCATOR_MAX_LATITUDE: f64 = 85.051_128_779_806_59;

/// An angle (degrees) brought between -180 and 180, one already there unchanged: of a longitude less another, the short
/// way from one to the other, across the antimeridian where it is shorter
#[must_use]
pub fn wrap_degrees(angle: f64) -> f64 {
    if angle.abs() <= 180.0 {
        angle
    } else {
        (angle + 180.0).rem_euclid(360.0) - 180.0
    }
}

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

/// A longitude's copy nearest another, within half a turn of it (degrees): past ±180° beside the antimeridian, so that
/// a line, a box or a mean of places on both sides of it does not go round the world
#[must_use]
pub fn longitude_near(lon: f64, near: f64) -> f64 {
    lon - 360.0 * ((lon - near) / 360.0).round()
}

/// Mercator coordinates in [0, 1] to longitude and latitude (degrees)
#[must_use]
pub fn lon_lat(m: DVec2) -> DVec2 {
    let lat = mercator_latitude(m.y).to_degrees();

    DVec2::new(m.x * 360.0 - 180.0, lat)
}

/// Unit vector from the body's center (x: lon 0 lat 0, y: lon 90° E, z: north pole) of a Mercator point
#[must_use]
pub fn unit(m: DVec2) -> DVec3 {
    let lon = m.x * 2.0 * PI - PI;
    let lat = mercator_latitude(m.y);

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
/// `IGNF:LAMB93` 2154, the old names of Web Mercator 3857 (the SDK's `epsgCode`). None for another name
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
        2154 | 9793 | 9794 => Some([-9.86, 41.15, 10.38, 51.56]),
        _ => None,
    }
}

/// Whether an EPSG code is a geographic CRS built in (WGS 84, ETRS89, RGF93, one for isard): what `Crs::from_epsg`
/// makes `Crs::Geographic`, without building the projections (a module that needs no projection carries none)
#[must_use]
pub const fn is_geographic_epsg(code: u32) -> bool {
    matches!(code, 4326 | 4258 | 4171 | 9777 | 9782)
}

/// Whether EPSG gives the latitude or the northing before the longitude or the easting: its geographic CRSs, and the
/// two UPS zones of WGS 84 (the other CRSs built in are easting first)
const fn is_north_first_epsg(code: u32) -> bool {
    is_geographic_epsg(code) || matches!(code, 32_661 | 32_761)
}

/// Whether the coordinates of a CRS of this name are written latitude or northing first: as EPSG orders its axes when it
/// is named by its code there (`CRS:84` and the IGN's `IGNF:WGS84G`, the same CRS, are longitude first)
#[must_use]
pub fn is_north_first(name: &str) -> bool {
    name.to_ascii_uppercase().contains("EPSG") && epsg_code(name).is_some_and(is_north_first_epsg)
}

impl Crs {
    /// The CRS of an EPSG code; None if not built in
    #[must_use]
    pub fn from_epsg(code: u32) -> Option<Self> {
        match code {
            code if is_geographic_epsg(code) => Some(Self::Geographic),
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

    /// Points of `stride` numbers each (longitude, latitude, then numbers left alone: a height) to its coordinates, in
    /// place; a last point of two numbers or more converted too. Written here for the same reason as `forward_many`
    pub fn forward_strided(&self, points: &mut [f64], stride: usize) {
        for p in points.chunks_mut(stride.max(2)).filter(|p| p.len() >= 2) {
            let xy = self.forward(p[0], p[1]);

            (p[0], p[1]) = (xy.x, xy.y);
        }
    }

    /// Its coordinates, `stride` numbers a point, to longitudes and latitudes, in place (`forward_strided`'s inverse)
    pub fn inverse_strided(&self, points: &mut [f64], stride: usize) {
        for p in points.chunks_mut(stride.max(2)).filter(|p| p.len() >= 2) {
            let lon_lat = self.inverse(DVec2::new(p[0], p[1]));

            (p[0], p[1]) = (lon_lat.x, lon_lat.y);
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

/// WGS 84's first eccentricity squared
const WGS84_E2: f64 = Ellipsoid::WGS84.f * (2.0 - Ellipsoid::WGS84.f);

/// The bearing (degrees, clockwise from true north) at which the grid north of a CRS known only by its conversions
/// (an application's, proj4js) points up at a longitude and latitude: ten metres of its grid's north either side of
/// the point, back to longitudes and latitudes, measured on WGS 84's ellipsoid, where a degree of longitude is the
/// parallel's radius N cos φ and one of latitude the meridian's M: N / M = (1 - e² sin² φ) / (1 - e²). Within some
/// 1e-5 degree of the exact convergence (`Crs::convergence`), which a CRS isard computes takes instead
pub fn grid_north_of(forward: impl Fn(DVec2) -> DVec2, inverse: impl Fn(DVec2) -> DVec2, lon: f64, lat: f64) -> f64 {
    let at = forward(DVec2::new(lon, lat));
    let south = inverse(at - DVec2::new(0.0, 10.0));
    let north = inverse(at + DVec2::new(0.0, 10.0));
    let (sin, cos) = lat.to_radians().sin_cos();
    // Within half a turn: either side of the antimeridian, one longitude near -180° and the other near 180°
    let east = (longitude_near(north.x, south.x) - south.x) * cos * (1.0 - WGS84_E2 * sin * sin) / (1.0 - WGS84_E2);

    east.atan2(north.y - south.y).to_degrees()
}

/// Where the scale of a polar stereographic projection is given
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PolarScale {
    /// True on this standard parallel (degrees; EPSG's variant B)
    TrueAt(f64),
    /// This much at the pole (variant A)
    AtPole(f64),
}

impl PolarScale {
    /// From the two numbers a caller without this type gives: the standard parallel, NaN without one, then the scale at
    /// the pole, read only without a standard parallel
    #[must_use]
    pub fn of_numbers(lat_ts: f64, k0: f64) -> Self {
        if lat_ts.is_nan() {
            Self::AtPole(k0)
        } else {
            Self::TrueAt(lat_ts)
        }
    }

    /// The two numbers `of_numbers` reads, NaN for the one it does not have
    fn numbers(self) -> [f64; 2] {
        match self {
            Self::TrueAt(lat_ts) => [lat_ts, f64::NAN],
            Self::AtPole(k0) => [f64::NAN, k0],
        }
    }
}

/// A CRS as the parameters it is made from: what a proj4 definition says (`proj4::parameters`), the same families and
/// numbers as the SDK's projection constructors take (`lambertConformalConic`…), angles in degrees, lengths in metres.
/// The SDK reads a definition in its texts module and hands these, as numbers (`numbers`, `from_numbers`), to the
/// geodesy module, which then reads no text
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CrsParameters {
    /// Longitudes and latitudes
    Geographic,
    /// Web Mercator (EPSG:3857)
    WebMercator,
    /// A CRS built in, by its EPSG code
    Epsg(u32),
    /// Lambert Conformal Conic
    Conic {
        /// The ellipsoid
        ellipsoid: Ellipsoid,
        /// The latitude and longitude of origin
        origin: (f64, f64),
        /// The standard parallels
        parallels: (f64, f64),
        /// The false easting and northing
        false_origin: (f64, f64),
    },
    /// Polar stereographic of a standard parallel (EPSG's variant B), or of a scale at the pole (variant A)
    Polar {
        /// The ellipsoid
        ellipsoid: Ellipsoid,
        /// North or south pole
        north: bool,
        /// Where its scale is given
        scale: PolarScale,
        /// The longitude of origin
        lon0: f64,
        /// The false easting and northing
        false_origin: (f64, f64),
    },
    /// Transverse Mercator
    Transverse {
        /// The ellipsoid
        ellipsoid: Ellipsoid,
        /// The central meridian
        lon0: f64,
        /// The scale on the central meridian
        k0: f64,
        /// The false easting and northing
        false_origin: (f64, f64),
    },
}

impl CrsParameters {
    /// How many numbers `numbers` writes: the family's, then up to eight parameters (NaN past them)
    pub const NUMBERS: usize = 9;

    /// The CRS these parameters make; None for an EPSG code not built in
    #[must_use]
    pub fn crs(self) -> Option<Crs> {
        let projection = match self {
            Self::Geographic => return Some(Crs::Geographic),
            Self::WebMercator => return Some(Crs::WebMercator),
            Self::Epsg(code) => return Crs::from_epsg(code),
            Self::Conic {
                ellipsoid,
                origin,
                parallels,
                false_origin,
            } => Projection::Conic(Conic::new(ellipsoid, origin, parallels, false_origin)),
            Self::Polar {
                ellipsoid,
                north,
                scale,
                lon0,
                false_origin,
            } => Projection::Conic(match scale {
                PolarScale::TrueAt(lat_ts) => Conic::polar(ellipsoid, north, lat_ts, lon0, false_origin),
                PolarScale::AtPole(k0) => Conic::polar_at_pole(ellipsoid, north, k0, lon0, false_origin),
            }),
            Self::Transverse {
                ellipsoid,
                lon0,
                k0,
                false_origin,
            } => Projection::Transverse(Transverse::new(ellipsoid, lon0, k0, false_origin)),
        };

        Some(Crs::Projected(projection))
    }

    /// The parameters as numbers: the family (0 longitudes and latitudes, 1 Web Mercator, 2 an EPSG code, 3 a conic,
    /// 4 a polar stereographic, 5 a transverse Mercator), then its parameters in the constructors' order, the
    /// ellipsoid as its semi-major axis and flattening first
    #[must_use]
    pub fn numbers(self) -> [f64; Self::NUMBERS] {
        let mut numbers = [f64::NAN; Self::NUMBERS];
        let (family, parameters): (f64, &[f64]) = match self {
            Self::Geographic => (0.0, &[]),
            Self::WebMercator => (1.0, &[]),
            Self::Epsg(code) => (2.0, &[f64::from(code)]),
            Self::Conic {
                ellipsoid: e,
                origin,
                parallels,
                false_origin,
            } => (
                3.0,
                &[
                    e.a,
                    e.f,
                    origin.0,
                    origin.1,
                    parallels.0,
                    parallels.1,
                    false_origin.0,
                    false_origin.1,
                ],
            ),
            Self::Polar {
                ellipsoid: e,
                north,
                scale,
                lon0,
                false_origin,
            } => (
                4.0,
                &[
                    e.a,
                    e.f,
                    f64::from(u8::from(north)),
                    scale.numbers()[0],
                    scale.numbers()[1],
                    lon0,
                    false_origin.0,
                    false_origin.1,
                ],
            ),
            Self::Transverse {
                ellipsoid: e,
                lon0,
                k0,
                false_origin,
            } => (5.0, &[e.a, e.f, lon0, k0, false_origin.0, false_origin.1]),
        };

        numbers[0] = family;
        numbers[1..=parameters.len()].copy_from_slice(parameters);

        numbers
    }

    /// The parameters `numbers` wrote; None for numbers of no family
    #[must_use]
    pub fn from_numbers(numbers: &[f64]) -> Option<Self> {
        let n = |i: usize| numbers.get(i).copied().unwrap_or(f64::NAN);
        let ellipsoid = Ellipsoid::new(n(1), n(2));

        // The family as written: 0 to 5, nothing else
        #[expect(clippy::float_cmp, reason = "a whole number written by `numbers`")]
        let family = (0..6u8).find(|family| f64::from(*family) == n(0))?;

        Some(match family {
            0 => Self::Geographic,
            1 => Self::WebMercator,
            2 => Self::Epsg(u32::try_from(n(1) as i64).ok()?),
            3 => Self::Conic {
                ellipsoid,
                origin: (n(3), n(4)),
                parallels: (n(5), n(6)),
                false_origin: (n(7), n(8)),
            },
            4 => Self::Polar {
                ellipsoid,
                north: n(3) > 0.5,
                scale: PolarScale::of_numbers(n(4), n(5)),
                lon0: n(6),
                false_origin: (n(7), n(8)),
            },
            _ => Self::Transverse {
                ellipsoid,
                lon0: n(3),
                k0: n(4),
                false_origin: (n(5), n(6)),
            },
        })
    }
}

/// What a name was registered as (`Registry::register`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Named<A> {
    /// A CRS isard computes (read from a proj4 definition, or built)
    Crs(Crs),
    /// A CRS computed outside isard, by its caller: whatever the caller keeps to find it again
    Application(A),
}

/// The CRSs an application names (`registerCrs('EPSG:27572', '+proj=lcc …')`), over the built-in ones: a registered
/// name wins. Names are compared by their EPSG code when they have one (`EPSG:2154` is
/// `urn:ogc:def:crs:EPSG::2154`), else trimmed and in capitals
///
/// `A` is what the caller keeps of a CRS it computes itself (`Named::Application`). A few names at most: kept in a
/// list, which the geodesy module carries lighter than a hash map
#[derive(Clone, Debug)]
pub struct Registry<A> {
    named: Vec<(NameKey, Named<A>)>,
}

impl<A> Default for Registry<A> {
    fn default() -> Self {
        Self { named: Vec::new() }
    }
}

/// The form a CRS name is compared by: its EPSG code, else the name trimmed and in capitals (ASCII)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameKey {
    /// A name of an EPSG code (`EPSG:2154`, `urn:ogc:def:crs:EPSG::2154`)
    Epsg(u32),
    /// Another name, trimmed and in capitals
    Name(String),
}

impl<A> Registry<A> {
    /// The form a name is compared by
    #[must_use]
    pub fn key(name: &str) -> NameKey {
        epsg_code(name).map_or_else(|| NameKey::Name(name.trim().to_ascii_uppercase()), NameKey::Epsg)
    }

    /// Names a CRS, over a built-in one of that name
    pub fn register(&mut self, name: &str, named: Named<A>) {
        let key = Self::key(name);

        self.named.retain(|(k, _)| *k != key);
        self.named.push((key, named));
    }

    /// What a name was registered as, if it was
    #[must_use]
    pub(crate) fn registered(&self, name: &str) -> Option<Named<&A>> {
        let key = Self::key(name);

        self.named
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, named)| match named {
                Named::Crs(crs) => Named::Crs(*crs),
                Named::Application(application) => Named::Application(application),
            })
    }

    /// The CRS of a name: registered, else built in; None for an unknown name
    #[must_use]
    pub fn get(&self, name: &str) -> Option<Named<&A>> {
        self.registered(name).or_else(|| Crs::from_name(name).map(Named::Crs))
    }

    /// The built-in CRS of a name not registered (its EPSG code is the CRS)
    #[must_use]
    pub fn built_in(&self, name: &str) -> Option<Crs> {
        if self.registered(name).is_some() {
            return None;
        }

        Crs::from_name(name)
    }

    /// Whether a name is longitudes and latitudes, needing no reprojection: built in and not registered
    #[must_use]
    pub fn is_geographic(&self, name: &str) -> bool {
        self.built_in(name).is_some_and(|crs| crs.is_geographic())
    }

    /// The area of use of a built-in CRS not registered (`area_of_use`)
    #[must_use]
    pub fn area_of_use(&self, name: &str) -> Option<[f64; 4]> {
        self.built_in(name).and(epsg_code(name)).and_then(area_of_use)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_geographic_crs_is_north_first_by_its_epsg_code_only() {
        for name in ["EPSG:4326", "urn:ogc:def:crs:EPSG::4171", "epsg:32661"] {
            assert!(is_north_first(name), "{name}");
        }
        for name in ["CRS:84", "IGNF:WGS84G", "EPSG:2154", "nowhere"] {
            assert!(!is_north_first(name), "{name}");
        }
    }

    #[test]
    fn parameters_cross_as_numbers_and_make_the_same_crs() {
        let lambert93 = CrsParameters::Conic {
            ellipsoid: Ellipsoid::GRS80,
            origin: (46.5, 3.0),
            parallels: (49.0, 44.0),
            false_origin: (700_000.0, 6_600_000.0),
        };

        for parameters in [
            CrsParameters::Geographic,
            CrsParameters::WebMercator,
            CrsParameters::Epsg(2154),
            lambert93,
            CrsParameters::Transverse {
                ellipsoid: Ellipsoid::WGS84,
                lon0: 3.0,
                k0: 0.9996,
                false_origin: (500_000.0, 0.0),
            },
        ] {
            let crossed = CrsParameters::from_numbers(&parameters.numbers());

            assert_eq!(crossed.and_then(CrsParameters::crs), parameters.crs(), "{parameters:?}");
        }
        assert_eq!(lambert93.crs(), Crs::from_epsg(2154));
        assert_eq!(CrsParameters::from_numbers(&[7.0]), None);
    }

    #[test]
    fn the_metres_per_mercator_unit_are_the_equator_s_halved_at_60_degrees() {
        assert!((web_mercator_metres_at(0.5) - 40_075_016.686).abs() < 1e-3);
        // 60° north: y = (1 - ln(tan(π/4 + π/6)) / π) / 2
        let y = (1.0 - (PI / 4.0 + PI / 6.0).tan().ln() / PI) / 2.0;

        assert!((web_mercator_metres_at(y) / web_mercator_metres_at(0.5) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn a_longitude_s_copy_is_within_half_a_turn() {
        for (lon, near, copy) in [
            (2.0, 3.0, 2.0),
            (-179.0, 179.0, 181.0),
            (179.0, -179.0, -181.0),
            (-541.0, 0.0, 179.0),
        ] {
            assert_eq!(longitude_near(lon, near), copy, "{lon} near {near}");
        }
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
            let mut strided = [lon, lat, 7.0, lon + 1.0, lat - 1.0, 8.0, lon, lat];

            crs.forward_strided(&mut strided, 3);
            assert_eq!(strided[3..5], points[1], "{code}");
            assert_eq!(strided[5], 8.0);
            assert_eq!(strided[6..], points[0], "{code}");
            crs.inverse_strided(&mut strided, 3);
            assert!((strided[0] - lon).abs() < 1e-9, "{code}");
            assert_eq!(strided[2], 7.0, "{code}");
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
    fn the_grid_north_of_conversions_is_the_convergence() {
        for (code, lon, lat) in [
            (2154, -4.49, 48.39),
            (2154, 7.75, 48.58),
            (32631, 0.5, 45.0),
            (3031, 60.0, -75.0),
            // Its grid's north crosses the antimeridian
            (3413, 179.999_99, 75.0),
            (3413, -179.999_99, 75.0),
        ] {
            let crs = Crs::from_epsg(code).unwrap();
            let numeric = grid_north_of(|p| crs.forward(p.x, p.y), |p| crs.inverse(p), lon, lat);

            assert!(
                (numeric - crs.convergence(lon, lat).to_degrees()).abs() < 1e-4,
                "{code} {numeric}"
            );
        }
    }

    #[test]
    fn lambert_93_area_of_use_holds_paris_and_corsica() {
        let [west, south, east, north] = area_of_use(2154).unwrap();

        for (lon, lat) in [(2.35, 48.85), (9.45, 42.15), (-4.49, 48.39)] {
            assert!(west < lon && lon < east && south < lat && lat < north, "{lon} {lat}");
        }
        assert_eq!(area_of_use(3857), None);
    }

    #[test]
    fn the_conic_zones_on_rgf93s_v2_and_v2b() {
        for zone in 0..9 {
            let [v1, v2, v2b] =
                [3942, 9822, 9842].map(|first| Crs::from_epsg(first + zone).unwrap().forward(4.0, 46.0));

            assert_eq!((v1, v1), (v2, v2b));
        }
        assert!(Crs::from_epsg(9831).is_none() && Crs::from_epsg(9841).is_none());
    }

    #[test]
    fn lambert_93_on_rgf93s_v2_and_v2b() {
        for code in [9793, 9794] {
            let at = Crs::from_epsg(code).unwrap().forward(2.3461, 48.8462);

            // `cs2cs OGC:CRS84 EPSG:9794`
            assert!(
                (at - DVec2::new(652_011.881_7, 6_860_882.565_5)).length() < 1e-3,
                "{code}: {at}"
            );
        }
    }
}
