//! A failed request as it goes from one module to another through the page or its workers: an `Error` with an
//! `askAgain` property (`"never"`, `"refused"`, `"slower"`, `"later"`: `AskAgain`), which the worker protocol carries
//! beside its message (`decoding/tasks.ts`), so that the module that asked follows the one retry rule. TypeScript reads
//! the same four words (`util/fetch.ts`).

use crate::FetchError;
use crate::retry::{AskAgain, ask_again};
use wasm_bindgen::prelude::*;

const PROPERTY: &str = "askAgain";

/// The JavaScript error of a request about the file or the tile at `url`: `isard: <url>: <why>`
#[must_use]
pub fn thrown(url: &str, error: &FetchError) -> JsValue {
    let again = match ask_again(error) {
        AskAgain::Never => "never",
        AskAgain::Refused => "refused",
        AskAgain::Slower => "slower",
        AskAgain::Later => "later",
    };
    let thrown = js_sys::Error::new(&format!("isard: {url}: {error}"));

    // A plain property of a new object: only a frozen object refuses one
    match js_sys::Reflect::set(&thrown, &JsValue::from_str(PROPERTY), &JsValue::from_str(again)) {
        Ok(_) => thrown.into(),
        Err(refused) => refused,
    }
}

/// When what failed with `thrown` is worth asking again, and its message; later for an error that does not say
#[must_use]
pub fn caught(thrown: &JsValue) -> (AskAgain, String) {
    let field = |name: &str| {
        js_sys::Reflect::get(thrown, &JsValue::from_str(name))
            .ok()
            .and_then(|value| value.as_string())
    };
    let again = match field(PROPERTY).as_deref() {
        Some("never") => AskAgain::Never,
        Some("refused") => AskAgain::Refused,
        Some("slower") => AskAgain::Slower,
        _ => AskAgain::Later,
    };

    (again, field("message").unwrap_or_default())
}
