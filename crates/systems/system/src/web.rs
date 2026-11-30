//! The browser's ports, from a page or a worker alike: `fetch` with the page's request rules (`rules`), `setTimeout`.
//! A request is aborted when its future is dropped, or past its `Timeout`.

pub mod rules;

use crate::ports::clock::Clock;
use crate::ports::fetch::{Body, Fetch, FetchError, Request, has_body};
use std::cell::Cell;
use std::rc::Rc;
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
    fn set_timeout(handler: &js_sys::Function, ms: i32) -> JsValue;

    /// The global `clearTimeout`
    #[wasm_bindgen(js_name = clearTimeout)]
    fn clear_timeout(id: &JsValue);
}

/// The browser: the page's or the worker's `fetch` and timers
#[derive(Clone, Copy, Debug, Default)]
pub struct Browser;

impl Fetch for Browser {
    /// The body as the browser gives it, outside the module's memory
    type Body = js_sys::Uint8Array;

    async fn fetch(&self, request: &Request) -> Result<Option<js_sys::Uint8Array>, FetchError> {
        // Refused (`setAllowedOrigins`, reported by the page's check): never asked
        if !rules::allowed_url(&request.url) {
            return Err(FetchError::Refused);
        }

        let controller = web_sys::AbortController::new().map_err(|e| no_answer(&e))?;
        let mut abort = AbortOnDrop(Some(controller.clone()));
        let init = web_sys::RequestInit::new();

        init.set_signal(Some(&controller.signal()));
        rules::fetch_priority(&init, request.priority.name());
        rules::request_headers(&init, &request.url, &[]).map_err(|e| no_answer(&e))?;

        // Which timer aborted it, if one did
        let timed_out = Rc::new(Cell::new(false));
        let abort_after = |after: Duration| {
            let (controller, timed_out) = (controller.clone(), timed_out.clone());

            Timer::new(after, move || {
                timed_out.set(true);
                controller.abort();
            })
        };
        let body_timer = request.timeout.map(|t| abort_after(t.body));
        let answer_timer = request.timeout.map(|t| abort_after(t.answer));
        let failed = |error: JsValue| {
            if timed_out.get() {
                FetchError::TimedOut
            } else {
                no_answer(&error)
            }
        };
        let response: web_sys::Response = JsFuture::from(fetch_with_init(&request.url, &init))
            .await
            .map_err(failed)?
            .unchecked_into();

        drop(answer_timer);
        // Nothing there, or an error: its body left unread (aborted with the request)
        if !has_body(response.status())? {
            return Ok(None);
        }

        let buffer = JsFuture::from(response.array_buffer().map_err(|e| no_answer(&e))?)
            .await
            .map_err(failed)?;

        drop(body_timer);
        abort.0 = None;

        Ok(Some(js_sys::Uint8Array::new(&buffer)))
    }
}

impl Body for js_sys::Uint8Array {
    fn into_bytes(self) -> Vec<u8> {
        self.to_vec()
    }
}

impl Clock for Browser {
    async fn sleep(&self, duration: Duration) {
        let promise = js_sys::Promise::new(&mut |resolve, _| {
            set_timeout(&resolve, millis(duration));
        });

        // A timer's promise never rejects
        let _ = JsFuture::from(promise).await;
    }
}

/// The error of a request that got no answer, with the browser's message
fn no_answer(error: &JsValue) -> FetchError {
    let message = error
        .dyn_ref::<js_sys::Error>()
        .map_or_else(|| error.as_string().unwrap_or_default(), |e| String::from(e.message()));

    FetchError::Network(message)
}

/// A duration in the whole milliseconds `setTimeout` takes
fn millis(duration: Duration) -> i32 {
    i32::try_from(duration.as_millis()).unwrap_or(i32::MAX)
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

/// A `setTimeout` that runs `then` after its delay, cleared when dropped before
struct Timer {
    id: JsValue,
    _then: Closure<dyn FnMut()>,
}

impl Timer {
    fn new(after: Duration, then: impl FnOnce() + 'static) -> Self {
        let then = Closure::once(then);
        let id = set_timeout(then.as_ref().unchecked_ref(), millis(after));

        Self { id, _then: then }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        clear_timeout(&self.id);
    }
}
