//! The defense module (`isard_defense_bg.wasm`): what the SDK's `isard/military` asks of `isard-layers::defense` on
//! the page, exposed to JavaScript. Embedded in the package as the map module is, and compiled at the first call that
//! needs it (`packages/typescript/src/defense/module.ts`), so that a page without a military plan compiles none of
//! it. Only the JavaScript boundary is here: the control points, the options and the graphics cross as JSON, the
//! facade reading them back (`generated/defense/module.ts`); the images a layer of military symbols asked its provider
//! for are kept here (`MilitarySymbolImages`, read by `defense/symbols.ts`).

use isard_layers::defense::symbol_images::{Symbol, SymbolImages};
use isard_layers::defense::tactical::{self, TacticalGraphic, TacticalOptions};
use wasm_bindgen::prelude::*;

/// The JSON of a value made here (its types serialize without failing)
fn json(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
}

/// The kind of graphic a SIDC names, if one drawn here: in letters (MIL-STD-2525C), its scheme `G` (tactical graphics)
/// and its function; in digits (MIL-STD-2525D and E, APP-6D and E), its symbol set 25 (control measures) and its
/// entity
#[cfg_attr(
    isard_api,
    api(function, module = "defense", json, returns = "TacticalKind | undefined")
)]
#[wasm_bindgen(js_name = tacticalKind)]
#[must_use]
pub fn tactical_kind(sidc: &str) -> String {
    json(&tactical::kind(sidc))
}

/// A tactical graphic from its SIDC (`GFGPGLB--------` in letters, `10032500001101000000` in digits) and its control
/// points (longitude, latitude): a line's points in order, an axis's from its start to its tip, an area's ring.
/// Undefined for a SIDC not drawn here (see `tacticalKind`) or fewer than two points
///
/// # Errors
///
/// Throws when `points` are not positions or `options` not a graphic's
#[cfg_attr(
    isard_api,
    api(
        function,
        module = "defense",
        json,
        default = "options = {}",
        returns = "TacticalGraphic | undefined"
    )
)]
#[wasm_bindgen(js_name = tacticalGraphic)]
pub fn tactical_graphic(
    sidc: &str,
    #[cfg_attr(isard_api, api(ts = "readonly (LonLat | Position)[]", json))] points: &str,
    #[cfg_attr(isard_api, api(ts = "TacticalOptions", json))] options: &str,
) -> Result<String, JsError> {
    // A position's longitude and latitude, its altitude left out
    let points: Vec<[f64; 2]> = serde_json::from_str::<Vec<Vec<f64>>>(points)?
        .iter()
        .map(|point| point.first_chunk::<2>().copied())
        .collect::<Option<_>>()
        .ok_or_else(|| JsError::new("isard: a control point is [longitude, latitude]"))?;
    let options: TacticalOptions = serde_json::from_str(options).map_err(|e| JsError::new(&format!("isard: {e}")))?;

    Ok(json(&tactical::graphic(sidc, &points, &options)))
}

/// Several graphics as one: their lines, areas and labels together, those undefined left out
///
/// # Errors
///
/// Throws when `graphics` are not graphics
#[cfg_attr(isard_api, api(function, module = "defense", json, returns = "TacticalGraphic"))]
#[wasm_bindgen(js_name = mergeTactical)]
pub fn merge_tactical(
    #[cfg_attr(isard_api, api(ts = "readonly (TacticalGraphic | undefined)[]", json))] graphics: &str,
) -> Result<String, JsError> {
    let graphics: Vec<Option<TacticalGraphic>> =
        serde_json::from_str(graphics).map_err(|e| JsError::new(&format!("isard: {e}")))?;

    Ok(json(&tactical::merge(graphics.into_iter().flatten())))
}

/// The images a layer of military symbols has asked its provider for (`isard-layers::defense::symbol_images`): the page
/// asks the provider what is `missing`, tells here what it drew (`keep`), then reads each feature's icon (`icons`).
/// Freed with its layer
#[wasm_bindgen(js_name = MilitarySymbolImages)]
#[derive(Default)]
pub struct MilitarySymbolImages {
    images: SymbolImages,
}

#[wasm_bindgen(js_class = MilitarySymbolImages)]
impl MilitarySymbolImages {
    /// No image asked yet
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// What to ask the provider for `symbols` (JSON: each feature's `{ sidc, fields }`, its fields the text of a JSON object) drawn `size` CSS pixels across
    /// (default 30): the requests of the images not asked yet, as JSON (`{ key, sidc, size, fields, pixelRatio }`)
    ///
    /// # Errors
    ///
    /// Throws when `symbols` are not symbols
    pub fn missing(&self, symbols: &str, size: Option<f64>) -> Result<String, JsError> {
        let symbols: Vec<Symbol> = serde_json::from_str(symbols).map_err(|e| JsError::new(&format!("isard: {e}")))?;

        Ok(json(&self.images.missing(&symbols, size)))
    }

    /// Keeps the provider's answer to the request `key`: its image's size and anchor, pixels
    pub fn keep(&mut self, key: &str, width: u32, height: u32, anchor_x: f64, anchor_y: f64) {
        self.images.keep(key, Some((width, height, anchor_x, anchor_y)));
    }

    /// Keeps that the provider drew nothing for the request `key`: its symbol absent, not asked again
    pub fn absent(&mut self, key: &str) {
        self.images.keep(key, None);
    }

    /// Each symbol's icon as JSON, in the order of `symbols`: `{ image, offset }`, the image's name empty for none
    ///
    /// # Errors
    ///
    /// Throws when `symbols` are not symbols
    pub fn icons(&mut self, symbols: &str, size: Option<f64>) -> Result<String, JsError> {
        let symbols: Vec<Symbol> = serde_json::from_str(symbols).map_err(|e| JsError::new(&format!("isard: {e}")))?;

        Ok(json(&self.images.icons(&symbols, size)))
    }

    /// Forgets the images no symbol had when the icons were last read (`icons`): the names of those to remove from the
    /// map
    #[wasm_bindgen(js_name = forgetUnused)]
    pub fn forget_unused(&mut self) -> Vec<String> {
        self.images.forget_unused()
    }

    /// Forgets every image, the layer being removed: the names of those to remove from the map
    #[wasm_bindgen(js_name = forgetAll)]
    pub fn forget_all(&mut self) -> Vec<String> {
        self.images.forget_all()
    }
}
