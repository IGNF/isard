//! The reading of what `GeoMap.report` recorded (`isard_map::report`), once a report: JSON in, JSON out, the layers
//! named by their ids. Declared for `bun run api`, which writes the SDK's (`map/module.api.ts`).

use isard_map::report::Recording;
use wasm_bindgen::prelude::*;

/// A recording read, as JSON (`isard_map::report::Analysis`)
///
/// # Errors
///
/// When `recording` is not the JSON of a recording (`isard_map::report::Recording`)
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = analyseRecording)]
pub fn analyse_recording(recording: &str) -> Result<String, JsError> {
    let analysis = Recording::from_json(recording)
        .map_err(|error| JsError::new(&error))?
        .analyse();

    serde_json::to_string(&analysis).map_err(JsError::from)
}
