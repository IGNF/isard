//! The page's rules for the requests of a WebAssembly module (`setRequestHeaders`, `setAllowedOrigins`), as the page
//! gives them to each module that downloads (the engine's, the vector tiles'): headers added by URL prefix, and the
//! page's check of where a request may go.

use crate::Priority;
use std::cell::RefCell;
use wasm_bindgen::JsValue;

/// Headers added to the requests whose URL starts with a prefix: the prefix and its name and value pairs
pub type HeaderRule = (String, Vec<(String, String)>);

thread_local! {
    /// Headers added to the requests by URL prefix, the shortest prefix first
    static REQUEST_HEADERS: RefCell<Vec<HeaderRule>> = const { RefCell::new(Vec::new()) };
    /// The page's check of a request's URL (whether it may go there, reported when not); none while any may
    static URL_CHECK: RefCell<Option<js_sys::Function>> = const { RefCell::new(None) };
}

/// Replaces the headers added to the requests by URL prefix: `prefixes[i]` with `counts[i]` name and value pairs, in
/// order, flattened into `pairs` (as the page sends them, `sendRules`)
pub fn set_request_headers(prefixes: Vec<String>, counts: Vec<u32>, pairs: Vec<String>) {
    let mut pairs = pairs.into_iter();
    let rules = prefixes
        .into_iter()
        .zip(counts)
        .map(|(prefix, count)| {
            let headers = (0..count)
                .filter_map(|_| Some((pairs.next()?, pairs.next()?)))
                .collect();

            (prefix, headers)
        })
        .collect();

    REQUEST_HEADERS.with(|r| *r.borrow_mut() = rules);
}

/// Replaces the page's check of a request's URL: `check(url)` false where a request may not go; none for any
pub fn set_url_check(check: Option<js_sys::Function>) {
    URL_CHECK.with(|c| *c.borrow_mut() = check);
}

/// The two exports by which a module that downloads is given the page's rules: written once here, each module of
/// `bindings/` needing its own (its memory is its own)
#[macro_export]
macro_rules! export_request_rules {
    () => {
        /// The headers the page adds to its requests by URL prefix (`setRequestHeaders`): `prefixes[i]` with `counts[i]`
        /// name and value pairs, in order, flattened into `pairs`
        #[wasm_bindgen::prelude::wasm_bindgen(js_name = setRequestHeaders)]
        pub fn set_request_headers(prefixes: Vec<String>, counts: Vec<u32>, pairs: Vec<String>) {
            $crate::web::rules::set_request_headers(prefixes, counts, pairs);
        }

        /// `check(url)`: false where a request may not go (`setAllowedOrigins`, reported by it); none for any
        #[wasm_bindgen::prelude::wasm_bindgen(js_name = setUrlCheck)]
        pub fn set_url_check(check: Option<js_sys::Function>) {
            $crate::web::rules::set_url_check(check);
        }
    };
}

/// Whether a request may go to `url` (`setAllowedOrigins`), the page reporting it when not. The check is called
/// outside the borrow (the page's report may set the rules again), and a check that throws refuses
#[must_use]
pub fn allowed_url(url: &str) -> bool {
    let check = URL_CHECK.with(|c| c.borrow().clone());

    check.is_none_or(|check| {
        check
            .call1(&JsValue::NULL, &JsValue::from_str(url))
            .is_ok_and(|allowed| allowed.as_bool() != Some(false))
    })
}

/// `url` as the rules' prefixes are written: absolute, as the browser resolves it in this page or worker (a raster's
/// template may be relative); as it is when the browser cannot
fn absolute(url: &str) -> String {
    web_sys::Request::new_with_str(url).map_or_else(|_| url.to_owned(), |request| request.url())
}

/// The headers of the rules matching `url`, in order (a longer prefix after, so that it wins); none when no rule
/// applies. The URL checked before (`allowed_url`)
///
/// # Errors
///
/// The browser refused a header
pub fn headers(url: &str) -> Result<Option<web_sys::Headers>, JsValue> {
    if REQUEST_HEADERS.with(|r| r.borrow().is_empty()) {
        return Ok(None);
    }

    let url = absolute(url);
    let matching: Vec<(String, String)> = REQUEST_HEADERS.with(|r| {
        r.borrow()
            .iter()
            .filter(|(prefix, _)| url.starts_with(prefix.as_str()))
            .flat_map(|(_, headers)| headers.iter().cloned())
            .collect()
    });

    if matching.is_empty() {
        return Ok(None);
    }

    let headers = web_sys::Headers::new()?;

    for (name, value) in &matching {
        headers.set(name, value)?;
    }

    Ok(Some(headers))
}

/// Sets the Fetch Priority of a request. Besides ordering, an explicit priority keeps Firefox from holding the request
/// back: by default it throttles plain fetches for as long as another request of the page is pending, ~10 s per slow
/// server response (`network.http.throttle.enable`)
pub fn fetch_priority(init: &web_sys::RequestInit, priority: Priority) {
    // Setting a property on a plain options object cannot fail; browsers without Fetch Priority ignore it
    let _ = js_sys::Reflect::set(
        init,
        &JsValue::from_str("priority"),
        &JsValue::from_str(priority.name()),
    );
}
