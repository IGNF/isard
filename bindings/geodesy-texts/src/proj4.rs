//! A proj4 definition read (`isard_geodesy::proj4::parameters`), declared for `bun run api`, which writes the SDK's
//! `readProj4` (`geodesy/geodesy.api.ts`): `registerCrs` hands its parameters to the geodesy module, which reads no
//! text, and the page sends them to the workers.

use isard_geodesy::proj4::parameters;
use wasm_bindgen::prelude::*;

/// The parameters of a proj4 definition's CRS (`isard_geodesy::crs::CrsParameters::numbers`), what `registerCrs` hands
/// the geodesy module for the name `name`
///
/// # Errors
/// For a definition isard cannot read, naming the CRS and saying why
#[cfg_attr(isard_api, api(function, module = "geodesy-texts"))]
#[wasm_bindgen(js_name = readProj4)]
pub fn read_proj4(name: &str, definition: &str) -> Result<Vec<f64>, JsError> {
    parameters(definition)
        .map(|parameters| parameters.numbers().to_vec())
        .map_err(|error| JsError::new(&format!("isard: {name}: {error}")))
}
