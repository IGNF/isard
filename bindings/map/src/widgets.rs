//! The widgets' logic (`isard_widgets`) for the SDK's controls: the functions declared for `bun run api`, which writes
//! the SDK's (`map/module.api.ts`); `ui/scale.ts` draws what they compute

use isard_map::camera::scale;
use isard_widgets::scale::{ScaleBar, length_label as written_length};
use wasm_bindgen::prelude::*;

/// What a scale bar shows (`scaleBar`)
#[cfg(isard_api)]
#[api(record, module = "map")]
pub struct ScaleBarShown {
    /// Metres, 1, 2 or 5 times a power of ten; NaN where the view sees no ground
    length: f64,
    /// CSS pixels; NaN where the view sees no ground
    width: f64,
}

/// The longest round length that fits in `maxWidth` CSS pixels where a pixel covers `metresPerPixel`, and its width;
/// both NaN where the view sees no ground (`metresPerPixel` NaN, or not positive)
#[cfg_attr(isard_api, api(function, module = "map", internal, returns = "ScaleBarShown"))]
#[wasm_bindgen(js_name = scaleBar)]
#[must_use]
pub fn scale_bar(metres_per_pixel: f64, max_width: f64) -> Vec<f64> {
    // A record crosses as the numbers of its fields: the facade makes the object, NaN for those left out
    ScaleBar::fit(metres_per_pixel, max_width).map_or_else(Vec::new, |bar| vec![bar.length, bar.width])
}

/// The round length shown for at most `metres`: 1, 2 or 5 times a power of ten (`roundLength(97)` is 50)
#[cfg_attr(isard_api, api(function, module = "map"))]
#[wasm_bindgen(js_name = roundLength)]
#[must_use]
pub fn round_length(metres: f64) -> f64 {
    scale::round_length(metres)
}

/// A length as the scale bar writes it: metres under 1 km (`500 m`), kilometres from there (`2 km`)
#[cfg_attr(isard_api, api(function, module = "map"))]
#[wasm_bindgen(js_name = lengthLabel)]
#[must_use]
pub fn length_label(metres: f64) -> String {
    written_length(metres)
}
