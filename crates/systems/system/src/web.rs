//! The browser's ports, from a page or a worker alike: `fetch` with the page's request rules (`rules`), `setTimeout`,
//! `performance.now()`, `createImageBitmap` (`images`), the console (`console`), a failure handed from one
//! module to another (`failures`), the page's task host (`tasks`), its values read by the exports (`values`). A request
//! is aborted by its caller's `AbortSignal`, past its `Timeout`, or when its future is dropped.
//!
//! No Rust closure is handed to the browser to call later: the timers call the `AbortController`'s own `abort`, bound
//! to it, so that nothing of this module's instance is called once the module is started again after a trap
//! (`__wbg_reset_state`); the caller then aborts the requests in progress through its signal.

pub mod console;
pub mod failures;
pub mod images;
pub mod rules;
pub mod tasks;
pub mod values;

use crate::ports::clock::Clock;
use crate::ports::fetch::{Fetch, FetchError, IntoBytes, Priority, Request, has_body};
use std::time::Duration;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen]
extern "C" {
    /// The global `fetch`: the page's, or the worker's
    #[wasm_bindgen(js_name = fetch)]
    fn fetch_with_init(input: &str, init: &web_sys::RequestInit) -> js_sys::Promise;

    /// The global `setTimeout`: its timer's id
    #[wasm_bindgen(js_name = setTimeout)]
    fn set_timeout(handler: &JsValue, ms: i32) -> JsValue;

    /// The global `clearTimeout`
    #[wasm_bindgen(js_name = clearTimeout)]
    fn clear_timeout(id: &JsValue);
}

/// The browser: the page's or the worker's `fetch` and timers, its requests aborted by the caller's signal if it gives
/// one
#[derive(Clone, Debug, Default)]
pub struct Browser {
    signal: Option<web_sys::AbortSignal>,
}

impl Browser {
    /// The browser, its requests aborted when `signal` is (the job that asked for them aborted, the module started again)
    #[must_use]
    pub const fn new(signal: Option<web_sys::AbortSignal>) -> Self {
        Self { signal }
    }
}

/// A request's Fetch Priority, as the page names it (`"high"`, `"low"`, `"auto"`), for the modules' exports that
/// download
mod priority {
    #![expect(
        missing_docs,
        reason = "wasm-bindgen's own items for a string enum: its `__Invalid` variant, its conversions"
    )]

    use wasm_bindgen::prelude::*;

    /// A request's Fetch Priority
    #[wasm_bindgen]
    #[derive(Clone, Copy)]
    pub enum FetchPriority {
        /// Before the others
        High = "high",
        /// After the others
        Low = "low",
        /// As the browser chooses
        Auto = "auto",
    }
}

pub use priority::FetchPriority;

impl From<FetchPriority> for Priority {
    fn from(priority: FetchPriority) -> Self {
        match priority {
            FetchPriority::High => Self::High,
            FetchPriority::Low => Self::Low,
            // `__Invalid`: a name the page does not send
            _ => Self::Auto,
        }
    }
}

impl IntoBytes for js_sys::Uint8Array {
    /// Copied into the module's memory
    fn into_bytes(self) -> Vec<u8> {
        self.to_vec()
    }
}

impl Fetch for Browser {
    /// The body as the browser gives it, outside the module's memory
    type Body = js_sys::Uint8Array;

    async fn fetch(&self, request: &Request) -> Result<Option<js_sys::Uint8Array>, FetchError> {
        // Refused (`setAllowedOrigins`, reported by the page's check): never asked
        if !rules::allowed_url(&request.url) {
            return Err(FetchError::Refused);
        }

        let no_answer = |e: JsValue| no_answer(&e);
        // Aborted past its timeouts, or when this future is dropped
        let own = web_sys::AbortController::new().map_err(no_answer)?;
        let mut abort = AbortOnDrop(Some(own.clone()));
        let signal = match &self.signal {
            Some(caller) => web_sys::AbortSignal::any(&js_sys::Array::of2(&own.signal(), caller)),
            None => own.signal(),
        };
        let init = web_sys::RequestInit::new();

        init.set_signal(Some(&signal));
        rules::fetch_priority(&init, request.priority);
        if request.reload {
            init.set_cache(web_sys::RequestCache::Reload);
        }
        let headers = match (rules::headers(&request.url).map_err(no_answer)?, &request.range) {
            (headers, None) => headers,
            (headers, Some(range)) => {
                let headers = match headers {
                    Some(headers) => headers,
                    None => web_sys::Headers::new().map_err(no_answer)?,
                };
                let bytes = format!("bytes={}-{}", range.start, range.end.saturating_sub(1).max(range.start));

                headers.set("Range", &bytes).map_err(no_answer)?;
                Some(headers)
            }
        };

        if let Some(headers) = headers {
            init.set_headers(&headers);
        }

        let (answer_timer, body_timer) = match request.timeout {
            Some(timeout) => (
                Some(Timer::abort_after(&own, timeout.answer)),
                Some(Timer::abort_after(&own, timeout.body)),
            ),
            None => (None, None),
        };
        let failed = |error: JsValue| failure(&signal, &error);
        let response: web_sys::Response = JsFuture::from(fetch_with_init(&request.url, &init))
            .await
            .map_err(failed)?
            .unchecked_into();

        drop(answer_timer);
        // Nothing there, or an error: its body left unread (aborted with the request)
        if !has_body(response.status())? {
            return Ok(None);
        }

        let buffer = JsFuture::from(response.array_buffer().map_err(no_answer)?)
            .await
            .map_err(failed)?;

        drop(body_timer);
        abort.0 = None;

        Ok(Some(js_sys::Uint8Array::new(&buffer)))
    }
}

thread_local! {
    /// The page's or the worker's high-resolution clock, looked up once
    static PERFORMANCE: Option<web_sys::Performance> = js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("performance"))
        .ok()
        .and_then(|performance| performance.dyn_into().ok());
}

impl Clock for Browser {
    /// `performance.now()`; the date's milliseconds where there is none
    fn now(&self) -> f64 {
        PERFORMANCE.with(|p| p.as_ref().map_or_else(js_sys::Date::now, web_sys::Performance::now))
    }

    async fn sleep(&self, duration: Duration) {
        let promise = js_sys::Promise::new(&mut |resolve, _| {
            set_timeout(resolve.as_ref(), millis(duration) as i32);
        });

        // A timer's promise never rejects
        let _ = JsFuture::from(promise).await;
    }
}

/// Why a request failed: past a timeout (its signal's reason a `TimeoutError`), aborted by its caller, or no answer
fn failure(signal: &web_sys::AbortSignal, error: &JsValue) -> FetchError {
    if !signal.aborted() {
        return no_answer(error);
    }

    let timed_out = signal
        .reason()
        .dyn_ref::<web_sys::DomException>()
        .is_some_and(|reason| reason.name() == "TimeoutError");

    if timed_out {
        FetchError::TimedOut
    } else {
        FetchError::Aborted
    }
}

/// The error of a request that got no answer, with the browser's message
fn no_answer(error: &JsValue) -> FetchError {
    FetchError::Network(message(error))
}

/// The message of an error the browser gave (an `Error`'s, or a text)
fn message(error: &JsValue) -> String {
    error
        .dyn_ref::<js_sys::Error>()
        .map_or_else(|| error.as_string().unwrap_or_default(), |e| String::from(e.message()))
}

/// A duration in the whole milliseconds the timers take, rounded up: a timer is never over before `duration`
fn millis(duration: Duration) -> u32 {
    u32::try_from(duration.as_nanos().div_ceil(1_000_000))
        .unwrap_or(i32::MAX as u32)
        .min(i32::MAX as u32)
}

/// Aborts its request when dropped before the request's end (its future dropped: cancelled)
struct AbortOnDrop(Option<web_sys::AbortController>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        if let Some(controller) = &self.0 {
            controller.abort();
        }
    }
}

thread_local! {
    /// `AbortController.prototype.abort` and the reason a timer gives it, looked up and made once
    static TIMEOUT: Option<(js_sys::Function, web_sys::DomException)> = timeout_abort();
}

/// `AbortController.prototype.abort` and a `TimeoutError`
fn timeout_abort() -> Option<(js_sys::Function, web_sys::DomException)> {
    let controller = web_sys::AbortController::new().ok()?;
    let abort = js_sys::Reflect::get(&controller, &JsValue::from_str("abort")).ok()?;
    let reason = web_sys::DomException::new_with_message_and_name("no answer in time", "TimeoutError").ok()?;

    Some((abort.unchecked_into(), reason))
}

/// A timer aborting a request with a `TimeoutError`, cleared when dropped before: the controller's own `abort`, bound
/// to it and its reason, no Rust closure
struct Timer(Option<JsValue>);

impl Timer {
    fn abort_after(controller: &web_sys::AbortController, after: Duration) -> Self {
        Self(TIMEOUT.with(|timeout| {
            let (abort, reason) = timeout.as_ref()?;

            Some(set_timeout(
                abort.bind1(controller, reason).as_ref(),
                millis(after) as i32,
            ))
        }))
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        if let Some(id) = &self.0 {
            clear_timeout(id);
        }
    }
}
