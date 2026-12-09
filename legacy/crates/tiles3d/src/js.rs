//! What the engines and the decoding module read and make in JavaScript (feature `js`)

use isard_data::features::PropertyValue;
use isard_layers::city::tiles3d::metadata::Properties;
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
                PropertyValue::Null => JsValue::NULL,
                PropertyValue::Bool(b) => JsValue::from_bool(*b),
                PropertyValue::Number(n) => JsValue::from_f64(*n),
                PropertyValue::Text(s) => JsValue::from_str(s),
            };
            // Setting a property on a fresh plain object cannot fail
            let _ = Reflect::set(&object, &JsValue::from_str(name), &value);
        }
        out.push(&object);
    }

    out.into()
}
