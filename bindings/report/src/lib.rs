//! The report module (`isard_report_bg.wasm`): the reading of what `GeoMap.report` recorded (`isard_map::report`), once
//! a report: JSON in, JSON out, the layers named by their places in the recording. A module of its own, fetched with
//! the first report: in the engine it took 28 KB of every page's first download, for a tool few pages call.

use isard_map::report::Recording;
use wasm_bindgen::prelude::*;

/// A recording read, as JSON (`isard_map::report::Analysis`)
///
/// # Errors
///
/// Throws (to JavaScript) when `recording` is not the JSON of a recording (`isard_map::report::Recording`)
#[wasm_bindgen(js_name = analyseRecording)]
pub fn analyse_recording(recording: &str) -> Result<String, JsError> {
    let analysis = Recording::from_json(recording).map_err(|error| JsError::new(&format!("isard: {error}")))?;

    Ok(serde_json::to_string(&analysis.analyse())?)
}
