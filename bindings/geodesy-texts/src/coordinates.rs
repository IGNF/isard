//! The coordinates control's text (`isard_widgets::coordinates`) for the SDK: the functions declared for `bun run api`,
//! which writes the SDK's (`geodesy/geodesy.api.ts`); `ui/coordinates.ts` shows what they write. Here rather than in
//! the map module: the control always converts through a CRS, which has this module compiled at the page's idle
//! (`geodesy/module.ts`), and UTM and MGRS are written here already

use isard_widgets::coordinates::CoordinatesText;
use wasm_bindgen::prelude::*;

/// The text shown, then the one a click copies
fn texts(text: CoordinatesText) -> Vec<String> {
    vec![text.shown, text.copied]
}

/// The coordinates control's texts for a position in a CRS, `[shown, copied]`: after `label` if one,
/// `X 652 000  Y 6 862 000` (or `lon …  lat …` if `geographic`), and `652000 6862000`, `decimals` decimals each; a dash
/// and nothing to copy where the position is not finite
#[cfg_attr(isard_api, api(function, module = "geodesy-texts", internal))]
#[wasm_bindgen(js_name = coordinatesText)]
#[must_use]
pub fn coordinates_text(label: &str, geographic: bool, x: f64, y: f64, decimals: u32) -> Vec<String> {
    texts(CoordinatesText::of_xy(label, geographic, x, y, decimals))
}

/// The coordinates control's texts for a position in UTM, `[shown, copied]`: `UTM 31N 447924 5412136` and
/// `31N 447924 5412136`; `UTM –` and nothing to copy out of 80° S to 84° N
#[cfg_attr(isard_api, api(function, module = "geodesy-texts", internal))]
#[wasm_bindgen(js_name = utmCoordinatesText)]
#[must_use]
pub fn utm_coordinates_text(lon: f64, lat: f64) -> Vec<String> {
    texts(CoordinatesText::of_utm(lon, lat))
}

/// The coordinates control's texts for a position in MGRS to the metre, `[shown, copied]`:
/// `MGRS 31U DQ 47923 12135` and `31U DQ 47923 12135`; `MGRS –` and nothing to copy out of 80° S to 84° N
#[cfg_attr(isard_api, api(function, module = "geodesy-texts", internal))]
#[wasm_bindgen(js_name = mgrsCoordinatesText)]
#[must_use]
pub fn mgrs_coordinates_text(lon: f64, lat: f64) -> Vec<String> {
    texts(CoordinatesText::of_mgrs(lon, lat))
}
