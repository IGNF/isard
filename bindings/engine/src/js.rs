//! The JavaScript values the web adapter's exports return (their TypeScript types are declared next to them), and its
//! errors

use js_sys::{Array, Object, Reflect};
use wasm_bindgen::JsValue;

/// A plain object from key-value pairs
pub fn object(entries: &[(&str, JsValue)]) -> JsValue {
    let out = Object::new();

    for (key, value) in entries {
        // Setting a property on a fresh plain object cannot fail
        let _ = Reflect::set(&out, &JsValue::from_str(key), value);
    }

    out.into()
}

/// A two-number tuple
pub fn pair(a: f64, b: f64) -> JsValue {
    Array::of2(&a.into(), &b.into()).into()
}

/// A JavaScript error of any error
pub fn thrown(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}

/// A property of a JavaScript value (undefined where it has none)
pub fn get(value: &JsValue, key: &str) -> JsValue {
    if !value.is_object() {
        return JsValue::UNDEFINED;
    }

    Reflect::get(value, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

/// A number property of a JavaScript value, None where it has none or another type
pub fn number(value: &JsValue, key: &str) -> Option<f64> {
    get(value, key).as_f64()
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
    js_sys::JSON::stringify(value).map_or_else(|_| "{}".to_owned(), String::from)
}

/// The setting the page gives as JSON, None for undefined or null: the setting taken off, or its default
pub fn setting_json(value: &JsValue) -> Option<String> {
    (!value.is_undefined() && !value.is_null()).then(|| json_of(value))
}
