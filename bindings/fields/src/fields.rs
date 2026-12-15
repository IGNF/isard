//! The grid module (`isard_grid_bg.wasm`): what the decoding workers run on a GRIB2 or NetCDF file
//! (`isard_layers::fields::task`: downloaded through the `Fetch` port of `isard-system::web`, the page's request rules,
//! read into grids given back as words) and on a city's buildings (`isard_analysis::street_wind`), loaded with the
//! first one.

use isard_layers::fields::task;
use isard_system::web::{Browser, rules};
use js_sys::BigUint64Array;
use wasm_bindgen::prelude::*;

/// A file of grids' task (`input`: `GridsTask::to_bytes`) run: downloaded, aborted by `signal`, and read; the words the
/// engine reads back (`fields::task::to_words`)
///
/// # Errors
///
/// `input` is not a task's, the download failed (`isard: <url>: HTTP <status>`, no answer, aborted), or the file is
/// neither GRIB2 nor classic NetCDF
#[wasm_bindgen(js_name = runGridsTask, unchecked_return_type = "BigUint64Array<ArrayBuffer>")]
pub async fn run_grids_task(input: Vec<u8>, signal: web_sys::AbortSignal) -> Result<JsValue, JsError> {
    let words = task::download_and_read(&Browser::new(Some(signal)), &input)
        .await
        .map_err(|e| JsError::new(&format!("isard: {e}")))?;

    Ok(BigUint64Array::from(&words[..]).into())
}

/// The headers the page adds to its requests by URL prefix (`setRequestHeaders`): `prefixes[i]` with `counts[i]` name
/// and value pairs, in order, flattened into `pairs`
#[wasm_bindgen(js_name = setRequestHeaders)]
pub fn set_request_headers(prefixes: Vec<String>, counts: Vec<u32>, pairs: Vec<String>) {
    rules::set_request_headers(prefixes, counts, pairs);
}

/// `check(url)`: false where a request may not go (`setAllowedOrigins`, reported by it); none for any
#[wasm_bindgen(js_name = setUrlCheck)]
pub fn set_url_check(check: Option<js_sys::Function>) {
    rules::set_url_check(check);
}

/// The flows of a city's streets for a wind of 1 m/s from the west and one from the south (see `street`): the east and
/// north velocities of each, `width` × `height` cells each
#[wasm_bindgen]
pub struct StreetFlow {
    east: (Vec<f32>, Vec<f32>),
    north: (Vec<f32>, Vec<f32>),
}

#[wasm_bindgen]
impl StreetFlow {
    /// The flow of a wind towards the east: its east velocities
    #[wasm_bindgen(js_name = eastU)]
    #[must_use]
    pub fn east_u(&self) -> js_sys::Float32Array {
        js_sys::Float32Array::from(&self.east.0[..])
    }

    /// The flow of a wind towards the east: its north velocities
    #[wasm_bindgen(js_name = eastV)]
    #[must_use]
    pub fn east_v(&self) -> js_sys::Float32Array {
        js_sys::Float32Array::from(&self.east.1[..])
    }

    /// The flow of a wind towards the north: its east velocities
    #[wasm_bindgen(js_name = northU)]
    #[must_use]
    pub fn north_u(&self) -> js_sys::Float32Array {
        js_sys::Float32Array::from(&self.north.0[..])
    }

    /// The flow of a wind towards the north: its north velocities
    #[wasm_bindgen(js_name = northV)]
    #[must_use]
    pub fn north_v(&self) -> js_sys::Float32Array {
        js_sys::Float32Array::from(&self.north.1[..])
    }
}

/// The flows of the streets of a grid of `width` × `height` cells round the buildings of `points` (their rings in
/// cells, from the north-west corner, interleaved; `ring_start` the first point of each ring and the end,
/// `polygon_start` the first ring of each polygon and the end), after `iterations` sweeps
#[wasm_bindgen(js_name = streetFlow)]
#[must_use]
pub fn street_flow(
    points: &[f64],
    ring_start: &[u32],
    polygon_start: &[u32],
    width: usize,
    height: usize,
    iterations: usize,
) -> StreetFlow {
    let solid = isard_analysis::street_wind::mask(points, ring_start, polygon_start, width, height);

    StreetFlow {
        east: isard_analysis::street_wind::flow(&solid, width, height, true, iterations),
        north: isard_analysis::street_wind::flow(&solid, width, height, false, iterations),
    }
}
