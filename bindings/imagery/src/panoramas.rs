//! The walk from panorama to panorama (`isard_layers::imagery::panoramas`) for the SDK's panoramas: the page listens
//! to the clicks, the wheel and the keys, and asks these (`imagery/panoramas.ts`)

use isard_layers::imagery::panoramas;
use wasm_bindgen::prelude::*;

/// The panoramas' positions (longitude, latitude each, one after the other) as pairs
fn pairs(positions: &[f64]) -> &[[f64; 2]] {
    positions.as_chunks::<2>().0
}

/// The index of the panorama nearest to `lon`, `lat` among `positions` (longitude, latitude each); -1 for none
#[cfg_attr(isard_api, api(function, module = "imagery", internal))]
#[wasm_bindgen(js_name = panoramaNearest)]
#[must_use]
pub fn panorama_nearest(positions: &[f64], lon: f64, lat: f64) -> i32 {
    panoramas::nearest(pairs(positions), [lon, lat]).map_or(-1, |i| i as i32)
}

/// The index of the nearest panorama of `positions` ahead of the eye on panorama `here` looking at `bearing` (degrees
/// clockwise from north), or behind it when not `forward`; -1 for none
#[cfg_attr(isard_api, api(function, module = "imagery", internal))]
#[wasm_bindgen(js_name = panoramaAhead)]
#[must_use]
pub fn panorama_ahead(positions: &[f64], here: u32, bearing: f64, forward: bool) -> i32 {
    panoramas::ahead(pairs(positions), here as usize, bearing, forward).map_or(-1, |i| i as i32)
}

/// The eye's height above the ground on a panorama standing `height` metres above the ellipsoid, the relief at
/// `ground` there (undefined where not known)
#[cfg_attr(isard_api, api(function, module = "imagery", internal))]
#[wasm_bindgen(js_name = panoramaEyeHeight)]
#[must_use]
pub fn panorama_eye_height(height: f64, ground: Option<f64>) -> f64 {
    panoramas::eye_height(height, ground)
}
