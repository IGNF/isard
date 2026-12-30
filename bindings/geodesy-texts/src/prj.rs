//! What a `.prj` (any WKT CRS) says (`isard_geodesy::file_crs::read_prj`), declared for `bun run api`, which writes the
//! SDK's `readWkt` (`generated/geodesy/geodesy.ts`); `crsOfWkt` (`geodesy/wkt.ts`) makes its projection with the
//! geodesy module.

use isard_geodesy::file_crs::{Method, WktCrs, read_prj};
use wasm_bindgen::prelude::*;

/// What a `.prj` (any WKT CRS) says: the EPSG code it names, or the projection of its parameters (a Lambert Conformal
/// Conic or a Transverse Mercator, angles in degrees, lengths in metres), and whether its axes put the latitude first;
/// no code and no method for a CRS isard cannot place
#[cfg(isard_api)]
#[api(record, module = "geodesy-texts", internal)]
pub struct WktRead {
    /// The EPSG code it names; undefined for a projection of its parameters, or a CRS not placed
    code: Option<u32>,
    /// Its projection's method: `conic` or `transverse`; `none` for a code, or a CRS not placed
    #[api(ts = "'none' | 'conic' | 'transverse'")]
    method: String,
    /// The ellipsoid's semi-major axis (metres) and flattening
    a: f64,
    f: f64,
    /// The latitude and longitude of origin
    lat0: f64,
    lon0: f64,
    /// A conic's standard parallels
    lat1: f64,
    lat2: f64,
    /// The scale on a transverse Mercator's central meridian
    k0: f64,
    /// The false easting and northing
    x0: f64,
    y0: f64,
    /// Whether its geographic CRS's axes put the latitude first (a WFS's output, the IGN's shapefiles in EPSG:4326)
    latitude_first: bool,
}

/// What a `.prj` (any WKT CRS) says (`WktRead`), its text read once
#[cfg_attr(isard_api, api(function, module = "geodesy-texts", internal, returns = "WktRead"))]
#[wasm_bindgen(js_name = readWkt)]
#[must_use]
pub fn read_wkt(text: &str) -> Vec<f64> {
    let prj = read_prj(text);
    let (code, method, parameters) = match prj.crs {
        Some(WktCrs::Epsg(code)) => (f64::from(code), 0.0, [f64::NAN; 9]),
        Some(WktCrs::Projection(p)) => {
            let method = match p.method {
                Method::Conic => 1.0,
                Method::Transverse => 2.0,
            };

            (
                f64::NAN,
                method,
                [p.a, p.f, p.lat0, p.lon0, p.lat1, p.lat2, p.k0, p.x0, p.y0],
            )
        }
        None => (f64::NAN, 0.0, [f64::NAN; 9]),
    };

    // A record crosses as the numbers of its fields, NaN for no code, the method the index of its name: the facade
    // makes the object
    let mut numbers = vec![code, method];

    numbers.extend(parameters);
    numbers.push(f64::from(u8::from(prj.latitude_first)));

    numbers
}
