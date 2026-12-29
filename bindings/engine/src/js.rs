//! The JavaScript values the web adapter's exports take and return (their TypeScript types are declared next to them):
//! those every module shares (`isard_system::web::values`), and the engine's own

use isard_data::features::PropertyValue;
pub use isard_system::web::values::{floats, get, list, milliseconds, number, numbers, object};
use js_sys::Array;
use wasm_bindgen::JsValue;

/// A two-number tuple
pub fn pair(a: f64, b: f64) -> JsValue {
    Array::of2(&a.into(), &b.into()).into()
}

/// The page's address, the base of its relative URLs (`document.baseURI`); none off a document
pub fn page_base() -> Option<String> {
    get(&get(&js_sys::global(), "document"), "baseURI").as_string()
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
