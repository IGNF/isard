//! Values of a style the page reads one at a time, or once a layer (`isard_layers::maplibre_style`,
//! `isard_layers::feature_layers`): a CSS color, zoom stops at a zoom, a ramp's texels, a sprite's URL, whether a style
//! layer is drawn as vectors. The functions are declared for `bun run api`, which writes the SDK's
//! (`map/module.api.ts`).

use isard_layers::feature_layers::style::{self, Stops};
use isard_layers::maplibre_style::Drawn;
use isard_layers::maplibre_style::color::parse_css_color;
use isard_layers::maplibre_style::sprites;
use wasm_bindgen::prelude::*;

/// A CSS color's red, green, blue and alpha, 0 to 1; empty for what is not one
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = cssColor)]
#[must_use]
pub fn css_color(css: &str) -> Vec<f64> {
    parse_css_color(css).map_or_else(Vec::new, |color| color.0.to_vec())
}

/// The value at a zoom of zoom stops (`stops`: a zoom then its value, in increasing zooms), linear between two,
/// constant outside; 0 without any
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = valueAtZoom)]
#[must_use]
pub fn value_at_zoom(stops: &[f64], zoom: f64) -> f64 {
    style::value_at(stops.as_chunks::<2>().0, zoom)
}

/// Zoom stops (a zoom then its value, in increasing zooms) as the shaders read them: four zooms, then the value at
/// each, the last stop repeated; more than four resampled over their range. A value that is not a number is 0
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = zoomStops)]
#[must_use]
pub fn zoom_stops(stops: &[f64]) -> Vec<f64> {
    let stops: Vec<[f64; 2]> = stops
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[zoom, value]| [zoom, if value.is_finite() { value } else { 0.0 }])
        .collect();

    Stops::of(&stops).floats().map(f64::from).to_vec()
}

/// The URL of a sprite's index or sheet: `json` or `png` after `url`, `@2x` before it for a high-density screen, before
/// the query of the URL if it has one
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = spriteFile)]
#[must_use]
pub fn sprite_file(url: &str, extension: &str, high_density: bool) -> String {
    sprites::sprite_file(url, extension, high_density)
}

/// The 256 RGBA texels of a ramp: its `values`, in any order, and the CSS color at each (black for what is not one)
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = rampColors)]
#[must_use]
#[expect(
    clippy::needless_pass_by_value,
    reason = "wasm-bindgen takes a list of texts by value"
)]
pub fn ramp_colors(values: &[f64], colors: Vec<String>) -> Vec<u8> {
    style::ramp_of(values.iter().copied().zip(colors.iter().map(String::as_str)))
}

/// Whether a style layer of type `kind` is drawn as vectors (`vectors()`): a fill, a background, a line, a circle, a
/// building; not a symbol nor a raster
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = isDrawnAsVectors)]
#[must_use]
pub fn is_drawn_as_vectors(kind: &str) -> bool {
    Drawn::of(kind).is_some()
}
