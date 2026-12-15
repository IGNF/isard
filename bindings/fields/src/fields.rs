//! The grid module (`isard_grid_bg.wasm`): what the decoding workers run on a GRIB2 or NetCDF file
//! (`isard_layers::fields`) and on a city's buildings (`isard_analysis::street_wind`), loaded with the first one. The
//! grids go to JavaScript as their description (JSON) and their values (a typed array copied once).

use isard_data::grids::Grid;
use wasm_bindgen::prelude::*;

/// The grids of a file
#[wasm_bindgen]
pub struct GridSet(Vec<Grid>);

#[wasm_bindgen]
impl GridSet {
    /// How many grids
    #[must_use]
    pub fn count(&self) -> usize {
        self.0.len()
    }

    /// Grid `i`'s description: name, standard name, units, level, time, width, height, bounds (JSON)
    #[must_use]
    pub fn meta(&self, i: usize) -> String {
        self.0.get(i).map_or_else(|| "null".into(), describe)
    }

    /// Grid `i`'s values, row after row from the north
    #[must_use]
    pub fn values(&self, i: usize) -> js_sys::Float32Array {
        js_sys::Float32Array::from(self.0.get(i).map_or(&[][..], |g| &g.values[..]))
    }
}

/// The grids of a GRIB2 or classic NetCDF file
///
/// # Errors
///
/// Throws (to JavaScript) when the file is of neither kind, malformed, or packed in a way not read
#[wasm_bindgen(js_name = readGrids)]
pub fn read_grids(bytes: &[u8]) -> Result<GridSet, JsValue> {
    isard_layers::fields::read(bytes)
        .map(GridSet)
        .map_err(|e| JsValue::from_str(&e))
}

/// A grid's description as JSON (no values), written by hand: a few flat fields, not worth serde and its share of the
/// module's size; its strings escaped (backslashes, quotes, control characters)
fn describe(g: &Grid) -> String {
    let text = |s: &str| {
        format!(
            "\"{}\"",
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace(|c: char| c.is_control(), " ")
        )
    };
    let optional = |s: Option<&String>| s.map_or_else(|| "null".into(), |s| text(s));
    let number = |x: f64| if x.is_finite() { format!("{x}") } else { "null".into() };
    let level = g.level.as_ref().map_or_else(
        || "null".into(),
        |(kind, value)| format!("{{\"kind\":{},\"value\":{}}}", text(kind), number(*value)),
    );

    format!(
        "{{\"name\":{},\"standardName\":{},\"units\":{},\"level\":{},\"time\":{},\"width\":{},\"height\":{},\"bounds\":[{}]}}",
        text(&g.name),
        optional(g.standard_name.as_ref()),
        optional(g.units.as_ref()),
        level,
        g.time.map_or_else(|| "null".into(), number),
        g.width,
        g.height,
        g.bounds.iter().map(|&b| number(b)).collect::<Vec<_>>().join(","),
    )
}

/// The flows of a city's streets for a wind of 1 m/s from the west and one from the south (see `street`): the east and
/// north velocities of each, `width` × `height` cells each
#[wasm_bindgen]
pub struct StreetFlow {
    east: (Vec<f32>, Vec<f32>),
    north: (Vec<f32>, Vec<f32>),
}

#[wasm_bindgen]
impl StreetFlow {
    /// The flow of a wind towards the east: its east velocities
    #[wasm_bindgen(js_name = eastU)]
    #[must_use]
    pub fn east_u(&self) -> js_sys::Float32Array {
        js_sys::Float32Array::from(&self.east.0[..])
    }

    /// The flow of a wind towards the east: its north velocities
    #[wasm_bindgen(js_name = eastV)]
    #[must_use]
    pub fn east_v(&self) -> js_sys::Float32Array {
        js_sys::Float32Array::from(&self.east.1[..])
    }

    /// The flow of a wind towards the north: its east velocities
    #[wasm_bindgen(js_name = northU)]
    #[must_use]
    pub fn north_u(&self) -> js_sys::Float32Array {
        js_sys::Float32Array::from(&self.north.0[..])
    }

    /// The flow of a wind towards the north: its north velocities
    #[wasm_bindgen(js_name = northV)]
    #[must_use]
    pub fn north_v(&self) -> js_sys::Float32Array {
        js_sys::Float32Array::from(&self.north.1[..])
    }
}

/// The flows of the streets of a grid of `width` × `height` cells round the buildings of `points` (their rings in
/// cells, from the north-west corner, interleaved; `ring_start` the first point of each ring and the end,
/// `polygon_start` the first ring of each polygon and the end), after `iterations` sweeps
#[wasm_bindgen(js_name = streetFlow)]
#[must_use]
pub fn street_flow(
    points: &[f64],
    ring_start: &[u32],
    polygon_start: &[u32],
    width: usize,
    height: usize,
    iterations: usize,
) -> StreetFlow {
    let solid = isard_analysis::street_wind::mask(points, ring_start, polygon_start, width, height);

    StreetFlow {
        east: isard_analysis::street_wind::flow(&solid, width, height, true, iterations),
        north: isard_analysis::street_wind::flow(&solid, width, height, false, iterations),
    }
}
