//! What a raster's URL says of its file, for the SDK: the functions declared for `bun run api`, which writes the SDK's
//! (`generated/map/module.ts`)

use wasm_bindgen::prelude::*;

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
