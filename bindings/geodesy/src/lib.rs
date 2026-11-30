//! The geodesy module (`isard_geodesy_bg.wasm`): `isard-geodesy` exposed to the SDK, so that the page, its workers,
//! the engine and the command line compute the Earth once. Embedded in the package and compiled when a CRS first needs
//! it, the calls then synchronous. Only the JavaScript boundary is here: every computation is `isard-geodesy`'s, and
//! the coordinate grids drawn with it `isard-layers::coordinate_grids`'.
//!
//! - `crs`: the SDK's built-in CRSs (`packages/typescript/src/geodesy/crs.ts`), a point at a time (its two numbers left
//!   in `out`, no allocation) or an array of points converted in place; a `.prj`'s CRS
//! - `mgrs`: UTM and MGRS, the functions `bun run api` writes into the SDK (`geodesy/geodesy.api.ts`)
//! - `coordinate_grids`: the lines and labels of the MGRS grid and of a CRS's grid over a view
//!   (`cartography/coordinate-grids.ts`)

mod coordinate_grids;
mod crs;
mod mgrs;

use std::cell::RefCell;
use wasm_bindgen::JsValue;

thread_local! {
    /// The JavaScript strings of the texts `text` made: each decoded once, not at every call
    static TEXTS: RefCell<Vec<(&'static str, JsValue)>> = const { RefCell::new(Vec::new()) };
}

/// A text as a JavaScript string, made once (a hemisphere's letter)
fn text(text: &'static str) -> JsValue {
    TEXTS.with_borrow_mut(|texts| {
        if let Some((_, value)) = texts.iter().find(|(known, _)| *known == text) {
            return value.clone();
        }

        let value = JsValue::from_str(text);

        texts.push((text, value.clone()));

        value
    })
}
