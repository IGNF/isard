//! The grid module (`isard_grid_bg.wasm`): what the decoding workers run on a GRIB2 or NetCDF file
//! (`isard_layers::fields::task`: downloaded through the `Fetch` port of `isard-system::web`, the page's request rules,
//! read into grids given back as words) and on a square of a city's streets (`isard_layers::fields::street_wind`: its
//! buildings read from the basemap's vector tiles, the flow round them solved), loaded with the first one.

use isard_layers::fields::{street_wind, task};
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

/// A street wind layer's task (`input`: `StreetWindTask::to_bytes`) run: the style and the vector tiles over its square
/// downloaded, aborted by `signal`, the flows round their buildings solved; the words the engine reads back
/// (`fields::street_wind::to_words`)
///
/// # Errors
///
/// `input` is not a task's, a download failed, or the style or a tile does not read
#[wasm_bindgen(js_name = runStreetWindTask, unchecked_return_type = "BigUint64Array<ArrayBuffer>")]
pub async fn run_street_wind_task(input: Vec<u8>, signal: web_sys::AbortSignal) -> Result<JsValue, JsError> {
    let words = street_wind::download_and_solve(&Browser::new(Some(signal)), &input)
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
