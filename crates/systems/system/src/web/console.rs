//! The browser's console, the page's or the worker's: what isard says to whoever develops with it

use wasm_bindgen::JsValue;

/// A warning for whoever develops with isard
pub fn warn(message: &str) {
    web_sys::console::warn_1(&JsValue::from_str(message));
}

/// An error for whoever develops with isard
pub fn error(message: &str) {
    web_sys::console::error_1(&JsValue::from_str(message));
}
