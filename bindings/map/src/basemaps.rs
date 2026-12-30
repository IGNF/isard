//! The map's basemaps by name (`isard_layers::xyz::basemaps`) for the SDK: the functions declared for `bun run api`,
//! which writes the SDK's (`generated/map/module.ts`); `cartography/basemaps.ts` reads them for `setBasemap`

use isard_layers::xyz::basemaps;
use wasm_bindgen::prelude::*;

/// The color of the globe under the basemap `name`'s tiles (its sea), RGB 0-1; NaN for a name that is not a basemap's
#[cfg_attr(isard_api, api(function, module = "map", internal, returns = "Rgb"))]
#[wasm_bindgen(js_name = basemapSea)]
#[must_use]
pub fn basemap_sea(name: &str) -> Vec<f64> {
    // A record crosses as the numbers of its fields: the facade makes the object
    basemaps::sea(name).map_or_else(Vec::new, |rgb| rgb.to_vec())
}

/// A color, its red, green and blue 0-1 (`basemapSea`)
#[cfg(isard_api)]
#[api(record, module = "map", internal)]
pub struct Rgb {
    r: f64,
    g: f64,
    b: f64,
}

/// Throws unless `name` is a basemap's (`ign-plan`), a former name with the one it has now
///
/// # Errors
///
/// When no basemap has this name
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = checkBasemap)]
pub fn check_basemap(name: &str) -> Result<(), JsError> {
    basemaps::check(name).map_err(|error| JsError::new(&format!("isard: {error}")))
}
