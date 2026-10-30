//! What the engines and the decoding module read and make in JavaScript (feature `js`)

use crate::decode::{Properties, Property};
use js_sys::{Array, Object, Reflect};
use wasm_bindgen::JsValue;

/// The properties of a tile's features as JavaScript: an array of one object per feature
#[must_use]
pub fn feature_properties(properties: &Properties) -> JsValue {
    let out = Array::new();

    for feature in &properties.features {
        let object = Object::new();

        for (name, value) in properties.names.iter().zip(feature) {
            let value = match value {
                Property::Null => JsValue::NULL,
                Property::Bool(b) => JsValue::from_bool(*b),
                Property::Number(n) => JsValue::from_f64(*n),
                Property::Text(s) => JsValue::from_str(s),
            };
            // Setting a property on a fresh plain object cannot fail
            let _ = Reflect::set(&object, &JsValue::from_str(name), &value);
        }
        out.push(&object);
    }

    out.into()
}
