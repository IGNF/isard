//! The widgets' logic (`isard_widgets`) for the SDK's controls: the functions declared for `bun run api`, which writes
//! the SDK's (`map/module.api.ts`); `ui/scale.ts` and `ui/minimap.ts` draw what they compute

use isard_map::camera::scale;
use isard_widgets::minimap::{self, MinimapView};
use isard_widgets::scale::{ScaleBar, length_label as written_length};
use wasm_bindgen::prelude::*;

/// What a scale bar shows (`scaleBar`)
#[cfg(isard_api)]
#[api(record, module = "map", internal)]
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

/// What the minimap looks at (`minimapView`), a camera for its map
#[cfg(isard_api)]
#[api(record, module = "map", internal)]
pub struct MinimapCamera {
    /// The map's centre
    #[api(ts = "LonLat")]
    center: [f64; 2],
    /// Zoom level, never under 0
    zoom: f64,
    /// 0: flat
    pitch: f64,
    /// 0: north up
    bearing: f64,
}

/// The minimap's camera for a map centred on `lonLat` at `zoom`: the same centre `zoomOffset` levels out (not under
/// 0), flat and north up
#[cfg_attr(isard_api, api(function, module = "map", internal, returns = "MinimapCamera"))]
#[wasm_bindgen(js_name = minimapView)]
#[must_use]
pub fn minimap_view(lon: f64, lat: f64, zoom: f64, zoom_offset: f64) -> Vec<f64> {
    let view = MinimapView::following([lon, lat], zoom, zoom_offset);

    // A record crosses as the numbers of its fields: the facade makes the object
    vec![view.center[0], view.center[1], view.zoom, view.pitch, view.bearing]
}

/// The outline of what a map shows on the minimap, from its bounds: the rectangle's corners walked round from the
/// south-west and closed, five longitude and latitude pairs one after the other
#[cfg_attr(isard_api, api(function, module = "map", internal))]
#[wasm_bindgen(js_name = minimapOutline)]
#[must_use]
pub fn minimap_outline(west: f64, south: f64, east: f64, north: f64) -> Vec<f64> {
    minimap::outline([west, south, east, north])
        .into_iter()
        .flatten()
        .collect()
}
