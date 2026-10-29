//! Building JavaScript values returned by the engine (their TypeScript types are declared next to the exports), and
//! the headers of its requests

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

/// Headers added to the requests whose URL starts with a prefix: the prefix and its name and value pairs
pub type HeaderRule = (String, Vec<(String, String)>);

thread_local! {
    /// Headers added to the requests by URL prefix (`setRequestHeaders`), the shortest prefix first
    static REQUEST_HEADERS: std::cell::RefCell<Vec<HeaderRule>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Replaces the headers added to the requests by URL prefix
pub fn set_request_headers(rules: Vec<HeaderRule>) {
    REQUEST_HEADERS.with(|r| *r.borrow_mut() = rules);
}
