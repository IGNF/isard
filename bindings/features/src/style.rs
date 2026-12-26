//! What the page asks of a style (`isard_layers`): the MapLibre expressions of the layers whose features it lists
//! itself (labels, volumes, roofs, military symbols) evaluated for a list of features, their properties a column each,
//! and the raster layers of a vector style, their opacity following the zoom. Read by the SDK's `style/values.ts` and
//! `cartography/vectortiles/companions.ts`.

use isard_layers::feature_layers::values::{self, Column, Values};
use isard_layers::maplibre_style::expression::{NumberFormat, plain_number};
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::rasters;
use js_sys::{Float64Array, Object};
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// The browser's `Intl.NumberFormat`, which knows how each language groups a number's digits
    #[wasm_bindgen(js_namespace = Intl, js_name = NumberFormat)]
    type PageNumberFormat;

    #[wasm_bindgen(constructor, js_namespace = Intl, js_class = NumberFormat, catch)]
    fn new(locale: Option<&str>, options: &Object) -> Result<PageNumberFormat, JsValue>;

    #[wasm_bindgen(method, js_class = NumberFormat)]
    fn format(this: &PageNumberFormat, number: f64) -> String;

    /// Its options
    #[wasm_bindgen(extends = Object)]
    type Digits;

    #[wasm_bindgen(method, setter, js_name = minimumFractionDigits)]
    fn set_least(this: &Digits, digits: Option<u32>);

    #[wasm_bindgen(method, setter, js_name = maximumFractionDigits)]
    fn set_most(this: &Digits, digits: Option<u32>);
}

thread_local! {
    /// The browser's formatter of each format met (a style has a few), None for a language or digits it refuses: making
    /// one takes ten times longer than writing a number with it
    static FORMATTERS: RefCell<Vec<(NumberFormat, Option<PageNumberFormat>)>> = const { RefCell::new(Vec::new()) };
}

/// The browser's formatter of a format, in the page's language if it names none
fn formatter(format: &NumberFormat) -> Option<PageNumberFormat> {
    let digits: Digits = Object::new().unchecked_into();

    digits.set_least(format.least_digits.map(|n| n as u32));
    digits.set_most(format.most_digits.map(|n| n as u32));

    PageNumberFormat::new(format.locale.as_deref(), &digits).ok()
}

/// A number as the browser writes it in a format, plainly where it refuses the format
fn page_number(number: f64, format: &NumberFormat) -> String {
    FORMATTERS.with_borrow_mut(|formatters| {
        let known = formatters.iter().position(|(f, _)| f == format).unwrap_or_else(|| {
            formatters.push((format.clone(), formatter(format)));
            formatters.len() - 1
        });

        formatters[known]
            .1
            .as_ref()
            .map_or_else(|| plain_number(number, format), |page| page.format(number))
    })
}

/// A JSON value from the page
fn json(text: &str) -> Result<Json, JsError> {
    Json::parse(text).map_err(|e| JsError::new(&format!("isard: not JSON (at byte {})", e.at)))
}

/// A JSON list from the page
fn list(text: &str) -> Result<Vec<Json>, JsError> {
    match json(text)? {
        Json::Array(list) => Ok(list),
        _ => Err(JsError::new("isard: a JSON list expected")),
    }
}

/// The MapLibre expressions of a style and its filter, compiled, then evaluated for a list of features whose properties
/// are given a column each (`isard_layers::feature_layers::values`): first those `names()` says, or every one of the
/// features if `computesNames()`; then `values` and `kept`
#[wasm_bindgen]
pub struct FeatureExpressions(values::FeatureExpressions);

#[wasm_bindgen]
impl FeatureExpressions {
    /// `expressions` (a JSON list) and the filter expression `filter` (JSON)
    ///
    /// # Errors
    /// A text that is not JSON, or not a list where one is
    #[wasm_bindgen(constructor)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "wasm-bindgen takes an optional text by value"
    )]
    pub fn new(expressions: &str, filter: Option<String>) -> Result<FeatureExpressions, JsError> {
        let filter = filter.as_deref().map(json).transpose()?;

        Ok(Self(values::FeatureExpressions::compile(
            &list(expressions)?,
            filter.as_ref(),
            page_number,
        )))
    }

    /// The names of the properties they read
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.0.names().to_vec()
    }

    /// Whether one computes the name of a property it reads: any of them, then
    #[wasm_bindgen(js_name = computesNames)]
    #[must_use]
    pub fn computes_names(&self) -> bool {
        self.0.computes_names()
    }

    /// The operators isard does not know, which give no value
    #[must_use]
    pub fn unsupported(&self) -> Vec<String> {
        self.0.unsupported().to_vec()
    }

    /// The property `name` of each feature, numbers only; `absent`: the features without it, whatever their number
    #[wasm_bindgen(js_name = setNumbers)]
    pub fn set_numbers(&mut self, name: &str, numbers: &[f64], absent: &[u32]) {
        self.0.set_column(name, Column::numbers(numbers, absent));
    }

    /// The property `name` of each feature, of any type: its distinct `values` as a JSON list, and each feature's place
    /// among them (`values::ABSENT` for one without it)
    ///
    /// # Errors
    /// A text that is not a JSON list
    #[wasm_bindgen(js_name = setValues)]
    pub fn set_values(&mut self, name: &str, values: &str, places: Vec<u32>) -> Result<(), JsError> {
        self.0.set_column(
            name,
            Column::Values {
                values: list(values)?,
                places,
            },
        );

        Ok(())
    }

    /// The properties forgotten, for another list of features
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The values of the expression number `k` for `count` features, one each, or a single one if it reads nothing of
    /// them: numbers, or else the text of a JSON list
    #[wasm_bindgen(unchecked_return_type = "Float64Array | string")]
    #[must_use]
    pub fn values(&self, k: usize, count: usize) -> JsValue {
        match self.0.values(k, count) {
            Values::Numbers(numbers) => Float64Array::from(numbers.as_slice()).into(),
            Values::Json(text) => text.into(),
        }
    }

    /// Whether the filter keeps each of `count` features, 1 or 0; empty without a filter
    #[must_use]
    pub fn kept(&self, count: usize) -> Vec<u8> {
        self.0.kept(count)
    }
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
