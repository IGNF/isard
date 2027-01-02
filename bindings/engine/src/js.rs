//! The JavaScript values the web adapter's exports take and return (their TypeScript types are declared next to them):
//! those every module shares (`isard_system::web::values`), and the engine's own

use isard_data::features::PropertyValue;
pub use isard_system::web::values::{floats, get, list, milliseconds, number, numbers, object};
use js_sys::Array;
use wasm_bindgen::{JsCast, JsValue};

/// What the page's code threw, as a message: an `Error`'s, else the value's text
pub fn thrown(error: &JsValue) -> String {
    error
        .dyn_ref::<js_sys::Error>()
        .map(|error| String::from(error.message()))
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"))
}

/// A two-number tuple
pub fn pair(a: f64, b: f64) -> JsValue {
    Array::of2(&a.into(), &b.into()).into()
}

/// The page's address, the base of its relative URLs (`document.baseURI`); none off a document
pub fn page_base() -> Option<String> {
    get(&get(&js_sys::global(), "document"), "baseURI").as_string()
}

/// A URL against the page's: the decoding workers fetch it or resolve others against it, and a relative URL would be
/// theirs
pub fn against_page(url: String) -> String {
    match page_base() {
        // Without its surrounding spaces, as a browser reads it
        Some(base) => isard_system::url::resolve(&base, url.trim()),
        None => url,
    }
}

/// A camera's pose as JavaScript reads it (`Camera`): center (degrees), zoom, pitch and bearing (degrees)
pub fn camera(pose: isard_map::camera::Pose) -> JsValue {
    object(&[
        ("center", pair(pose.lon, pose.lat)),
        ("zoom", pose.zoom.into()),
        ("pitch", pose.pitch.into()),
        ("bearing", pose.bearing.into()),
    ])
}

/// The page's object as JSON, read by serde; what JSON cannot hold (a function, a cycle) reads as an empty object
pub fn json_of(value: &JsValue) -> String {
    // `stringify` throws on a cycle and gives undefined for a function
    js_sys::JSON::stringify(value)
        .ok()
        .and_then(|text| text.as_string())
        .unwrap_or_else(|| "{}".to_owned())
}

/// A feature's property as JavaScript reads it
pub fn property_value(value: &PropertyValue) -> JsValue {
    match value {
        PropertyValue::Null => JsValue::NULL,
        PropertyValue::Bool(flag) => JsValue::from_bool(*flag),
        PropertyValue::Number(number) => JsValue::from_f64(*number),
        PropertyValue::Text(text) => JsValue::from_str(text),
    }
}

/// The setting the page gives as JSON, None for undefined or null: the setting taken off, or its default
pub fn setting_json(value: &JsValue) -> Option<String> {
    (!value.is_undefined() && !value.is_null()).then(|| json_of(value))
}
