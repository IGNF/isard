//! Earth-centred, earth-fixed positions (`isard_geodesy::body`) for the SDK, declared for `bun run api`, which writes
//! their function (`geodesy/geodesy.api.ts`).

use glam::DVec3;
use isard_geodesy::body;
use js_sys::Array;
use wasm_bindgen::prelude::*;

/// The longitude and latitude (degrees, WGS 84) of an earth-centred, earth-fixed position (metres): a 3D Tiles
/// bounding volume's, a glTF's `RTC_CENTER`
#[cfg_attr(isard_api, api(function, module = "geodesy", returns = "LonLat"))]
#[wasm_bindgen(js_name = ecefToLonLat, unchecked_return_type = "LonLat")]
#[must_use]
pub fn ecef_to_lon_lat(x: f64, y: f64, z: f64) -> JsValue {
    let p = body::from_ecef(DVec3::new(x, y, z));

    Array::of2(&p.x.into(), &p.y.into()).into()
}
