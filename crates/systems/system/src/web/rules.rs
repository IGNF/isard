//! The page's rules for the requests of a WebAssembly module (`setRequestHeaders`, `setAllowedOrigins`), as the page
//! gives them to each module that downloads (the engine's, the vector tiles'): headers added by URL prefix, and the
//! page's check of where a request may go.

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

/// The error of a request refused (`setAllowedOrigins`): final, never asked again
pub const REFUSED: &str = "isard: outside the allowed origins";

/// Whether a failure is a refusal: a module's (`REFUSED`), or a worker's (the page's `refusedError`, as its text)
#[must_use]
pub fn is_refused(error: &str) -> bool {
    error.contains("outside the allowed origins")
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

/// Sets on `init` the headers of the rules matching `url`, with `extra` (a range); nothing when none applies. The URL
/// checked before (`allowed_url`)
///
/// # Errors
///
/// The browser refused a header
pub fn request_headers(init: &web_sys::RequestInit, url: &str, extra: &[(&str, &str)]) -> Result<(), JsValue> {
    let matching: Vec<(String, String)> = REQUEST_HEADERS.with(|r| {
        r.borrow()
            .iter()
            .filter(|(prefix, _)| url.starts_with(prefix.as_str()))
            .flat_map(|(_, headers)| headers.iter().cloned())
            .collect()
    });

    if matching.is_empty() && extra.is_empty() {
        return Ok(());
    }

    let headers = web_sys::Headers::new()?;

    for (name, value) in matching
        .iter()
        .map(|(n, v)| (n.as_str(), v.as_str()))
        .chain(extra.iter().copied())
    {
        headers.set(name, value)?;
    }
    init.set_headers(&headers);

    Ok(())
}

/// Sets the Fetch Priority of a request (`"high"`, `"low"`, `"auto"`). Besides ordering, an explicit priority keeps
/// Firefox from holding the request back: by default it throttles plain fetches for as long as another request of the
/// page is pending, ~10 s per slow server response (`network.http.throttle.enable`)
pub fn fetch_priority(init: &web_sys::RequestInit, priority: &str) {
    // Setting a property on a plain options object cannot fail; browsers without Fetch Priority ignore it
    let _ = js_sys::Reflect::set(init, &JsValue::from_str("priority"), &JsValue::from_str(priority));
}
