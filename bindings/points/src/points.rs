//! The point cloud module (`isard_points_bg.wasm`): what the decoding workers run of a point cloud's task
//! (`isard_layers::lidar::task`), loaded with the first point cloud. A task downloads what the streaming asked for
//! through the `Fetch` port of `isard-system::web` (the page's request rules, the job's abort) and decodes it there:
//! a head's or a hierarchy page's bytes, a cell's or a Virtual Point Cloud's files (`LiDAR HD`'s index read from its
//! vector tile, the engine carrying no vector tile decoder), a node's vertices (a COPC chunk, an EPT or Potree 1.x
//! node's whole LAS or LAZ file, a Potree 2.0 node). Only the JavaScript boundary is here.

use isard_layers::lidar::task::{self, PointCloudTask};
use isard_system::web::{Browser, rules};
use js_sys::BigUint64Array;
use wasm_bindgen::prelude::*;

/// A point cloud's task (`input`: `PointCloudTask::to_bytes`) run: downloaded, aborted by `signal`, and decoded; the
/// words the engine reads back (`Loaded::to_words`: nothing at its URL, a URL the page's rules refuse and a server
/// asking for fewer requests among them)
///
/// # Errors
///
/// `input` is not a task's, the download failed (`isard: <url>: HTTP <status>`, no answer, aborted), or what came does
/// not decode
#[wasm_bindgen(js_name = runPointCloudTask, unchecked_return_type = "BigUint64Array<ArrayBuffer>")]
pub async fn run_point_cloud_task(input: Vec<u8>, signal: web_sys::AbortSignal) -> Result<JsValue, JsError> {
    let words = task::download_and_decode(&Browser::new(Some(signal)), &input)
        .await
        .map_err(|e| JsError::new(&format!("isard: {e}")))?;

    Ok(BigUint64Array::from(&words[..]).into())
}

/// Whether a task decodes a Potree 2.0 `BROTLI` node, which the Potree module runs (this one carries no Brotli)
///
/// # Errors
///
/// `input` is not a task's
#[wasm_bindgen(js_name = pointCloudTaskNeedsBrotli)]
pub fn point_cloud_task_needs_brotli(input: &[u8]) -> Result<bool, JsError> {
    Ok(PointCloudTask::from_bytes(input)
        .map_err(|e| JsError::new(&e))?
        .needs_brotli())
}

/// The headers the page adds to its requests by URL prefix (`setRequestHeaders`): `prefixes[i]` with `counts[i]` name
/// and value pairs, in order, flattened into `pairs`
#[wasm_bindgen(js_name = setRequestHeaders)]
pub fn set_request_headers(prefixes: Vec<String>, counts: Vec<u32>, pairs: Vec<String>) {
    rules::set_request_headers(prefixes, counts, pairs);
}

/// `check(url)`: false where a request may not go (`setAllowedOrigins`, reported by it); none for any
#[wasm_bindgen(js_name = setUrlCheck)]
pub fn set_url_check(check: Option<js_sys::Function>) {
    rules::set_url_check(check);
}
