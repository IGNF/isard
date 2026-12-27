//! The reading of what `GeoMap.report` recorded (`isard_map::report`), once a report: JSON in, JSON out, the layers
//! named by their places in the recording. Here and not in the map module, which every page compiles before its first
//! image and which reads no JSON: with it, that module would be more than twice as big.

use crate::engine::Engine;
use isard_map::report::Recording;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// A recording read, as JSON (`isard_map::report::Analysis`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `recording` is not the JSON of a recording (`isard_map::report::Recording`)
    #[wasm_bindgen(js_name = analyseRecording)]
    pub fn analyse_recording(&self, recording: &str) -> Result<String, crate::host::Error> {
        let analysis = Recording::from_json(recording)?.analyse();
        let json = serde_json::to_string(&analysis).map_err(|error| error.to_string())?;

        Ok(json)
    }
}
