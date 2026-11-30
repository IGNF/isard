//! UTM and MGRS (`isard_geodesy::mgrs`) for the SDK: each function declared for `bun run api`, which writes the SDK's
//! (`geodesy/geodesy.api.ts`), a position given as `[lon, lat]` there.

use isard_geodesy::mgrs::{self, Hemisphere, Utm};
use js_sys::Array;
use wasm_bindgen::prelude::*;

/// A position in UTM
#[cfg(isard_api)]
#[api(record, module = "geodesy")]
pub struct Utm {
    /// 1 to 60
    zone: u32,
    /// North or south of the equator: which false northing its zone takes
    #[api(ts = "'N' | 'S'")]
    hemisphere: String,
    /// Metres
    easting: f64,
    /// Metres
    northing: f64,
}

/// What `fromMgrs` reads: the position at the middle of the square it names, and that square's size
#[cfg(isard_api)]
#[api(record, module = "geodesy")]
pub struct MgrsPosition {
    #[api(ts = "LonLat")]
    lon_lat: [f64; 2],
    /// Metres a side of the square the text names (1 for ten digits, 100 000 for none)
    precision: f64,
}

/// A longitude and latitude as JavaScript takes them, `[lon, lat]`
fn lon_lat(lon: f64, lat: f64) -> JsValue {
    Array::of2(&lon.into(), &lat.into()).into()
}

fn error(e: &mgrs::MgrsError) -> JsError {
    JsError::new(&e.to_string())
}

/// The UTM zone of a position, Norway's and Svalbard's exceptions included
#[cfg_attr(isard_api, api(function, module = "geodesy"))]
#[wasm_bindgen(js_name = utmZone)]
#[must_use]
pub fn utm_zone(lon: f64, lat: f64) -> u32 {
    mgrs::utm_zone(lon, lat)
}

/// A position in UTM: its zone's, or another `zone`'s (a line drawn across a zone's edge). Throws out of 80° S to
/// 84° N, and for a zone out of 1 to 60
///
/// # Errors
/// A latitude out of UTM's.
#[cfg_attr(isard_api, api(function, module = "geodesy", returns = "Utm"))]
#[wasm_bindgen(js_name = toUtm, unchecked_return_type = "[number, 'N' | 'S', number, number]")]
pub fn to_utm(lon: f64, lat: f64, zone: Option<u32>) -> Result<JsValue, JsError> {
    let utm = mgrs::to_utm(lon, lat, zone).map_err(|e| error(&e))?;

    let hemisphere = JsValue::from_str(if utm.hemisphere == Hemisphere::South { "S" } else { "N" });

    // A record crosses as its fields in their order, one array: the facade makes the object
    Ok(Array::of4(&utm.zone.into(), &hemisphere, &utm.easting.into(), &utm.northing.into()).into())
}

/// A UTM position's longitude and latitude. Throws for a zone out of 1 to 60
///
/// # Errors
/// A zone out of 1 to 60.
#[cfg_attr(isard_api, api(function, module = "geodesy", takes = "Utm", returns = "LonLat"))]
#[wasm_bindgen(js_name = fromUtm, unchecked_return_type = "LonLat")]
pub fn from_utm(zone: u32, hemisphere: &str, easting: f64, northing: f64) -> Result<JsValue, JsError> {
    let hemisphere = if hemisphere == "S" {
        Hemisphere::South
    } else {
        Hemisphere::North
    };
    let p = mgrs::from_utm(&Utm {
        zone,
        hemisphere,
        easting,
        northing,
    })
    .map_err(|e| error(&e))?;

    Ok(lon_lat(p.x, p.y))
}

/// The latitude band of a latitude: its letter, `C` (80° S) to `X` (84° N)
#[cfg_attr(isard_api, api(function, module = "geodesy"))]
#[wasm_bindgen(js_name = latitudeBand)]
#[must_use]
pub fn latitude_band(lat: f64) -> String {
    mgrs::latitude_band(lat).to_string()
}

/// The two letters of the 100 km square of a UTM position
#[cfg_attr(isard_api, api(function, module = "geodesy", takes = "Utm"))]
#[wasm_bindgen(js_name = squareId)]
#[must_use]
pub fn square_id(zone: u32, easting: f64, northing: f64) -> String {
    mgrs::square_id(zone, easting, northing)
}

/// A position in MGRS, `precision` digits each (5: a metre, the default; 1: 10 km; 0: the square alone), as
/// `31U DQ 52123 12345`. Throws out of 80° S to 84° N
///
/// # Errors
/// A latitude out of UTM's.
#[cfg_attr(isard_api, api(function, module = "geodesy", default = "precision = 5"))]
#[wasm_bindgen(js_name = toMgrs)]
pub fn to_mgrs(lon: f64, lat: f64, precision: f64) -> Result<String, JsError> {
    // A number of digits as the page may give it: rounded, from 0 to 5
    let digits = precision.round().clamp(0.0, 5.0) as u32;

    mgrs::to_mgrs(lon, lat, digits).map_err(|e| error(&e))
}

/// Reads an MGRS position (`31UDQ5212312345`, `31U DQ 52123 12345`, lower case too): the middle of the square it
/// names. Throws on a text that is none
///
/// # Errors
/// A text that is not an MGRS position.
#[cfg_attr(isard_api, api(function, module = "geodesy", returns = "MgrsPosition"))]
#[wasm_bindgen(js_name = fromMgrs, unchecked_return_type = "[[number, number], number]")]
pub fn from_mgrs(text: &str) -> Result<JsValue, JsError> {
    let position = mgrs::from_mgrs(text).map_err(|e| error(&e))?;

    let lon_lat = lon_lat(position.lon_lat.x, position.lon_lat.y);

    Ok(Array::of2(&lon_lat, &position.precision.into()).into())
}
