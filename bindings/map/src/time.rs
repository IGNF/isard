//! The map's time (`isard_map::time`) for the SDK: the functions declared for `bun run api`, which writes the SDK's
//! (`map/module.api.ts`)

use isard_map::time::{steps, sun};
use wasm_bindgen::prelude::*;

/// Where the sun stands in the sky at a place and time
#[cfg(isard_api)]
#[api(record, module = "map")]
pub struct SunPosition {
    /// Degrees clockwise from north
    azimuth: f64,
    /// Degrees above the horizon
    altitude: f64,
}

/// The sun's azimuth (degrees clockwise from north) and altitude (degrees above the horizon) at a place and time
/// (the low-precision formulas of the Astronomical Almanac: within 0.05° from 1950 to 2050)
#[cfg_attr(isard_api, api(function, module = "map", returns = "SunPosition"))]
#[wasm_bindgen(js_name = sunPosition)]
#[must_use]
pub fn sun_position(time: f64, lon: f64, lat: f64) -> Vec<f64> {
    let sun = sun::position(time, lon, lat);

    // A record crosses as the numbers of its fields: the facade makes the object
    vec![sun.azimuth, sun.altitude]
}

/// How dark the night is under a sun at `altitude` (degrees): 0 by day, 1 at night, the twilight from 6° above the
/// horizon to 6° under it
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = sunNight)]
#[must_use]
pub fn sun_night(altitude: f64) -> f64 {
    sun::night(altitude)
}

/// The step of a series (`steps`, sorted from the earliest) shown at `time`: the index of the last one at or before it,
/// of the first before them all; -1 for no steps
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = stepAtOrBefore)]
#[must_use]
pub fn step_at_or_before(steps: &[f64], time: f64) -> i32 {
    steps::at_or_before(steps, time).map_or(-1, |i| i as i32)
}

/// The steps of a series (`steps`, sorted from the earliest) around `time`: the index of the one at or before it (the
/// first before them all) and of the one after it (-1 for none: after the last, before the first, or no steps)
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = stepsAround)]
#[must_use]
pub fn steps_around(steps: &[f64], time: f64) -> Vec<i32> {
    let (before, after) = steps::around(steps, time);
    let index = |i: Option<usize>| i.map_or(-1, |i| i as i32);

    vec![index(before), index(after)]
}
