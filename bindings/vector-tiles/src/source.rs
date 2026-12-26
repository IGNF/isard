//! The source tiles this worker keeps for its tasks (`isard_layers::vector_tiles::source_tiles`), and their
//! downloads: a tile asked by several tasks at once (a tile's task and its labels', the tiles cut from one source
//! tile, the trees and the lamps of a tile) is downloaded once, and its download is aborted when every task waiting
//! for it was cancelled. The module downloads over HTTP itself (`xyz::download`: its timeouts, its retries); a tile of
//! a file (`pmtiles://`, `mbtiles://`) or of a source in another grid (`regrid:`) is read by the worker's own reader,
//! given with each task, from the modules it loads for them (archives, regrid).

use isard_layers::vector_tiles::regrid::Regrid;
use isard_layers::vector_tiles::source_tiles::{SourceTile, SourceTiles};
use isard_layers::xyz::archive::ArchivedTile;
use isard_layers::xyz::download;
use isard_system::web::{Browser, FetchPriority};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, future_to_promise};

/// A source tile downloading: its download (settled once the tile is kept, or failed), what aborts it, and the tasks
/// waiting for it
struct Loading {
    download: js_sys::Promise,
    abort: web_sys::AbortController,
    waiting: u32,
}

thread_local! {
    /// The source tiles kept: none until the worker says its share (`setKeptBytes`, before its first task)
    static KEPT: RefCell<SourceTiles> = RefCell::new(SourceTiles::new(0));
    /// The source tiles downloading, by URL
    static LOADING: RefCell<HashMap<String, Loading>> = RefCell::default();
}

/// The bytes of source tiles this worker keeps at most: its share of the decoded tiles the map's quality allows the
/// pool (`decoding/task-pool.ts`). Said again after the module's instance is made again (a trap)
#[wasm_bindgen(js_name = setKeptBytes)]
pub fn set_kept_bytes(bytes: f64) {
    KEPT.with_borrow_mut(|kept| kept.set_capacity(bytes as usize));
}

/// The source tile at `url`, an empty one where the source has none: the one kept, or downloaded at `priority` (once
/// for every task asking meanwhile) and kept. `signal`: the task's cancellation; `other`: the worker's reader of the
/// tiles this module does not download (`(url, priority, signal) => Promise<Uint8Array | undefined>`)
///
/// # Errors
///
/// The download failed (`isard: <url>: …`), or the task was cancelled (the signal's reason)
pub async fn tile(
    url: &str,
    priority: FetchPriority,
    signal: &web_sys::AbortSignal,
    other: &js_sys::Function,
) -> Result<Rc<SourceTile>, JsValue> {
    if let Some(tile) = KEPT.with_borrow_mut(|kept| kept.get(url)) {
        return Ok(tile);
    }
    if signal.aborted() {
        return Err(signal.reason());
    }

    let download = LOADING.with_borrow_mut(|loading| -> Result<js_sys::Promise, JsValue> {
        if !loading.contains_key(url) {
            loading.insert(url.to_owned(), start(url, priority, other)?);
        }

        let entry = loading.get_mut(url).ok_or(JsValue::NULL)?;

        entry.waiting += 1;

        Ok(entry.download.clone())
    })?;
    let cancelled = js_sys::Promise::new(&mut |_, reject| {
        let once = web_sys::AddEventListenerOptions::new();

        once.set_once(true);
        // A signal that takes no listener never cancels: the task waits for its download
        let _ = signal.add_event_listener_with_callback_and_add_event_listener_options("abort", &reject, &once);
    });
    let settled = JsFuture::from(js_sys::Promise::race(&js_sys::Array::of2(&download, &cancelled))).await;

    // A download still listed is not over: this task was cancelled first, and the download goes with its last task
    LOADING.with_borrow_mut(|loading| {
        let Some(entry) = loading
            .get_mut(url)
            .filter(|entry| js_sys::Object::is(&entry.download, &download))
        else {
            return;
        };

        entry.waiting -= 1;
        if entry.waiting == 0 {
            entry.abort.abort();
            loading.remove(url);
        }
    });
    if signal.aborted() {
        return Err(signal.reason());
    }
    settled?;

    KEPT.with_borrow_mut(|kept| kept.get(url))
        .ok_or_else(|| JsValue::from_str(&format!("isard: {url}: let go before its task read it")))
}

/// The tile at `url` weighed again: a task read layers of it, kept with it
pub fn weigh(url: &str) {
    KEPT.with_borrow_mut(|kept| kept.weigh(url));
}

/// Starts the download of the tile at `url`: kept once in, then its promise resolves
fn start(url: &str, priority: FetchPriority, other: &js_sys::Function) -> Result<Loading, JsValue> {
    let abort = web_sys::AbortController::new()?;
    let (signal, other, url) = (abort.signal(), other.clone(), url.to_owned());
    let download = future_to_promise(async move {
        let body = read(&url, priority, signal.clone(), &other).await;

        // Its own entry only: once aborted, the entry of this URL may be the download that replaced it
        LOADING.with_borrow_mut(|loading| {
            if loading
                .get(&url)
                .is_some_and(|entry| js_sys::Object::is(&entry.abort.signal(), &signal))
            {
                loading.remove(&url);
            }
        });

        let tile = Rc::new(SourceTile::new(body?.unwrap_or_default()));

        KEPT.with_borrow_mut(|kept| kept.keep(&url, tile));

        Ok(JsValue::UNDEFINED)
    });

    Ok(Loading {
        download,
        abort,
        waiting: 0,
    })
}

/// The bytes of the tile at `url`, copied into the module's memory once; None where there is no tile
async fn read(
    url: &str,
    priority: FetchPriority,
    signal: web_sys::AbortSignal,
    other: &js_sys::Function,
) -> Result<Option<Vec<u8>>, JsValue> {
    let elsewhere = ArchivedTile::of_url(url).is_some() || !matches!(Regrid::asked(url), Ok(None));

    if elsewhere {
        let reading: js_sys::Promise = other
            .call3(&JsValue::NULL, &url.into(), &JsValue::from(priority), &signal)?
            .unchecked_into();
        let body = JsFuture::from(reading).await?;

        return Ok((!body.is_undefined()).then(|| js_sys::Uint8Array::new(&body).to_vec()));
    }

    let browser = Browser::new(Some(signal));
    let body = download::download(&browser, &browser, url, priority.into()).await;

    match body {
        Ok(body) => Ok(body.map(|body| body.to_vec())),
        Err(error) => Err(JsError::new(&format!("isard: {url}: {error}")).into()),
    }
}
