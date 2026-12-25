//! What the page asks of a style (`isard_layers`): the MapLibre expressions of the layers whose features it lists
//! itself (labels, volumes, roofs, military symbols) evaluated for a batch of features in one call, and the raster
//! layers of a vector style, their opacity following the zoom. Read by the SDK's `style/values.ts` and
//! `cartography/vectortiles/companions.ts`.

use isard_layers::feature_layers::values;
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::rasters;
use wasm_bindgen::prelude::*;

/// A JSON list from the page
fn list(text: &str) -> Result<Vec<Json>, JsError> {
    match Json::parse(text) {
        Ok(Json::Array(list)) => Ok(list),
        Ok(_) => Err(JsError::new("isard: a JSON list expected")),
        Err(e) => Err(JsError::new(&format!("isard: not JSON (at byte {})", e.at))),
    }
}

/// `expressions` (a JSON list) and the filter expression `filter` (JSON) evaluated for each feature, given by its
/// `properties` (a JSON list): `{ "values": [[…], …], "kept": […] | null, "unsupported": ["…"] }` as JSON
///
/// # Errors
/// A text that is not JSON, or not a list where one is
#[wasm_bindgen(js_name = evaluateFeatures)]
pub fn evaluate_features(expressions: &str, filter: Option<String>, properties: &str) -> Result<String, JsError> {
    let filter = filter
        .map(|text| {
            Json::parse(&text).map_err(|e| JsError::new(&format!("isard: a filter not JSON (at byte {})", e.at)))
        })
        .transpose()?;

    Ok(
        values::evaluate(&list(expressions)?, filter.as_ref(), &list(properties)?)
            .json()
            .to_string(),
    )
}

/// The raster layers of a vector style (`isard_layers::maplibre_style::rasters`)
#[wasm_bindgen]
pub struct StyleRasters(rasters::StyleRasters);

#[wasm_bindgen]
impl StyleRasters {
    /// Those of a style's `layers` (a JSON list) whose source is among `sources`
    ///
    /// # Errors
    /// Layers that are not a JSON list
    #[wasm_bindgen(constructor)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "wasm-bindgen takes a list of texts by value"
    )]
    pub fn new(layers: &str, sources: Vec<String>) -> Result<StyleRasters, JsError> {
        Ok(Self(rasters::StyleRasters::of(&list(layers)?, &sources)))
    }

    /// The source of each
    #[must_use]
    pub fn sources(&self) -> Vec<String> {
        self.0.sources()
    }

    /// How many backgrounds of the vector layer are drawn under them
    #[must_use]
    pub fn under(&self) -> usize {
        self.0.under()
    }

    /// The opacity of each at a zoom, 0 out of its zooms
    #[must_use]
    pub fn opacities(&self, zoom: f64) -> Vec<f64> {
        self.0.opacities(zoom)
    }
}
