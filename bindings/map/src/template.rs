//! A raster's tile template (`isard_layers::xyz::template`) for the SDK: the function declared for `bun run api`, which
//! writes the SDK's (`map/module.api.ts`); `cartography/raster.ts` reads it for the tiles the page draws (COGs, grids,
//! masks), the engine filling the template of those it fetches itself

use isard_layers::xyz::template;
use wasm_bindgen::prelude::*;

/// The template of a series at one of its times: `{time}` (or `%7Btime%7D`, in any case) replaced by `time`, as the
/// server takes it
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = urlAtTime)]
#[must_use]
pub fn url_at_time(template: &str, time: &str) -> String {
    template::at_time(template, time)
}

/// Whether a URL is a `GeoTIFF`'s (`.tif`, `.tiff`, before its query): read as a Cloud-Optimized one
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = isCog)]
#[must_use]
pub fn is_cog(url: &str) -> bool {
    isard_layers::xyz::cog::is_cog(url)
}

/// Whether a URL is a `GeoPackage`'s (`.gpkg`, before its query): a relief reads its elevations
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = isGeoPackage)]
#[must_use]
pub fn is_geopackage(url: &str) -> bool {
    isard_layers::xyz::archive::geopackage::elevations::is_geopackage(url)
}
