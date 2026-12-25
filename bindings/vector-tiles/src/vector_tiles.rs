//! The vector tiles module (`isard_vector_tiles_bg.wasm`): what the workers run on the vector tiles, the
//! computations `isard-layers`'. It downloads them through the worker's `fetch` (`xyz::download` over
//! `isard-system::web`, with the page's request rules: `setRequestHeaders`, `setUrlCheck`). It prepares those of
//! `vectorTiles().vectors()` for the engine in one call (`vector_tiles::task`: read by `vector_tiles::mvt`, styled
//! under the style the engine broadcast, `VectorTileTaskStyle`, cut to the tile and made ready for the GPU:
//! `runVectorTileTask`; or their styles alone when the task restyles a tile, the style's paint changed). It places the
//! trees, street lamps and street furniture of a tile (`city::placed`: `runPlacingTask`). Both tasks download their
//! source tile themselves and keep it for the next ones of the same tile (`source`). A worker loads the module with its
//! first tile, from where the page said it is.

use isard_layers::city::placed::layer;
use isard_layers::maplibre_style::Style;
use isard_layers::vector_tiles::task;
use isard_layers::xyz::download;
use isard_system::FetchError;
use isard_system::web::{Browser, FetchPriority, rules};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

mod source;

/// The bytes of the tile at `url` (`download::download`: given up when its server hangs, an error status asked again
/// twice), at `priority`, aborted with `signal`: the body is the browser's, never copied into the module; undefined
/// when there is no tile there or the page's rules refuse the URL. A tile of a file (`pmtiles://`, `mbtiles://`) is the
/// archives module's (`bindings/archives`)
///
/// # Errors
///
/// `isard: <url>: HTTP <status>`, no answer, timed out, aborted
#[wasm_bindgen(js_name = downloadTile, unchecked_return_type = "Uint8Array<ArrayBuffer> | undefined")]
pub async fn download_tile(
    url: String,
    priority: FetchPriority,
    signal: web_sys::AbortSignal,
) -> Result<JsValue, JsError> {
    let browser = Browser::new(Some(signal));
    let body = download::download(&browser, &browser, &url, priority.into()).await;

    downloaded(&url, body)
}

/// A download's body as the browser holds it, undefined for none, its error `isard: <url>: …`
fn downloaded(url: &str, body: Result<Option<js_sys::Uint8Array>, FetchError>) -> Result<JsValue, JsError> {
    match body {
        Ok(body) => Ok(body.map_or(JsValue::UNDEFINED, JsValue::from)),
        Err(error) => Err(JsError::new(&format!("isard: {url}: {error}"))),
    }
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

/// A vector tile prepared for the engine (`prepare::PreparedTile`), packed into one buffer (`packed::pack`) that the
/// page hands to the engine as it is (`cartography/worker/vectors.ts`), and the names of the patterns its styles point
/// at, whose places in the icon atlas the page asks the engine for and gives with it (its labels and the names of
/// their icons are in the buffer)
#[wasm_bindgen]
pub struct PreparedVectorTile {
    packed: Vec<u64>,
    patterns: Vec<String>,
}

#[wasm_bindgen]
impl PreparedVectorTile {
    /// Its buffer (`packed::pack`), copied out of the module's memory, taken once (empty after)
    #[must_use]
    pub fn packed(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.packed)
    }

    /// The names of the patterns its styles point at, by their index
    #[must_use]
    pub fn patterns(&self) -> Vec<String> {
        self.patterns.clone()
    }
}

/// The style a vector tile layer broadcast to the workers (`task::TaskStyle`: its layers drawn, compiled once, its
/// source's tile URL and deepest level, its roofs), under its version
#[wasm_bindgen]
pub struct VectorTileTaskStyle {
    /// Shared with a task waiting for its glyph ranges (`runVectorTileTask`)
    style: Rc<task::TaskStyle>,
    version: u32,
}

#[wasm_bindgen]
impl VectorTileTaskStyle {
    /// The style `version` from the bytes the engine broadcast
    ///
    /// # Errors
    ///
    /// The bytes are not a vector tile style (`task::TaskStyle::read`)
    #[wasm_bindgen(constructor)]
    pub fn new(version: u32, bytes: &[u8]) -> Result<VectorTileTaskStyle, JsError> {
        Ok(Self {
            style: Rc::new(task::TaskStyle::read(bytes).map_err(|e| JsError::new(&e))?),
            version,
        })
    }

    /// The operators of its expressions isard does not know (they give no value)
    #[must_use]
    pub fn unsupported(&self) -> Vec<String> {
        self.style.style.unsupported.clone()
    }

    /// The URL of the source tile of the task `input` (`task::VectorTileTask`)
    ///
    /// # Errors
    ///
    /// `input` is not a vector tile task's
    #[wasm_bindgen(js_name = sourceUrl)]
    pub fn source_url(&self, input: &[u8]) -> Result<String, JsError> {
        let task = task::VectorTileTask::from_bytes(input).map_err(|e| JsError::new(&e))?;

        Ok(self.style.source_url(&task))
    }
}

/// Resolves in a turn of the worker's event loop of its own (a message's, posted on a channel of its own). The tasks of
/// the tiles cut from one source tile all wait for its download: resumed together, they would all run before the first
/// one's answer left, the tiles under the camera shown at once after the last instead of one by one (MapLibre's workers
/// run a task a message too)
async fn own_turn() -> Result<(), JsValue> {
    let channel = web_sys::MessageChannel::new()?;
    let turn = js_sys::Promise::new(&mut |resolve, _| channel.port1().set_onmessage(Some(&resolve)));

    channel.port2().post_message(&JsValue::UNDEFINED)?;
    JsFuture::from(turn).await?;
    channel.port1().close();

    Ok(())
}

/// The task of a vector tile (`task::run_labelled`, the one the native threads run too): the tile `input` names,
/// its source tile downloaded at `priority` or found among those this worker keeps (`source::tile`; none there: its
/// backgrounds alone), read under `style`, cut, made ready for the GPU and packed, with its labels; or its features'
/// styles alone packed when the task restyles it. `covered`: where 3D buildings take the place of raised ones (west,
/// south, east, north each, degrees). `signal`: the task's cancellation; `other`: the worker's reader of the tiles
/// this module does not download. A tile whose labels lack glyph ranges (the worker's first tiles of a font) goes
/// without them, marked so (`packed::labels_later`): its fills and lines drawn at once, a labels task of its tile
/// brings them; a labels task fetches the ranges first, through the worker's `fetch`, and runs again
///
/// # Errors
///
/// `input` is not a vector tile task's, its source tile could not be downloaded, the tile is malformed, it names a
/// newer style than `style`, or the task was cancelled
#[wasm_bindgen(js_name = runVectorTileTask, unchecked_return_type = "Promise<PreparedVectorTile>")]
pub fn run_vector_tile_task(
    style: &VectorTileTaskStyle,
    input: &[u8],
    covered: &[f64],
    priority: FetchPriority,
    signal: web_sys::AbortSignal,
    other: js_sys::Function,
) -> js_sys::Promise {
    let (style, version) = (Rc::clone(&style.style), style.version);
    let task = task::VectorTileTask::from_bytes(input);
    let covered = covered.to_vec();

    wasm_bindgen_futures::future_to_promise(async move {
        let task = task.map_err(|e| JsError::new(&e))?;
        let url = style.source_url(&task);
        let tile = source::tile(&url, priority, &signal, &other).await?;

        own_turn().await?;
        // Cancelled while the tasks before it ran
        if signal.aborted() {
            return Err(signal.reason());
        }

        let run = || {
            task::run_labelled((&*style, version), &task, &tile.bytes, covered.as_chunks::<4>().0)
                .map_err(|e| JsError::new(&format!("isard: the vector tile {url}: {e}")))
        };
        let (mut packed, patterns, _, missing) = run()?;
        let Some(labels) = style.labels.as_ref().filter(|_| !missing.is_empty()) else {
            return Ok(PreparedVectorTile { packed, patterns }.into());
        };

        // A tile drawn does not wait for its labels' glyphs: it goes now, a labels task of its tile brings them
        if !task.labels_alone {
            isard_layers::vector_tiles::packed::labels_later(&mut packed);

            return Ok(PreparedVectorTile { packed, patterns }.into());
        }

        let browser = Browser::new(None);

        labels.glyphs.load(&browser, &browser, &missing).await;

        let (packed, patterns, ..) = run()?;

        Ok(PreparedVectorTile { packed, patterns }.into())
    })
}

/// Who reads the furniture's own source layers of a tile (`SourceTile::layers`): the same for every furniture task
const FURNITURE_READER: u32 = 0;

thread_local! {
    /// The number of the next placing style of this worker (`PlacingStyle::reader`)
    static NEXT_READER: std::cell::Cell<u32> = const { std::cell::Cell::new(FURNITURE_READER + 1) };
}

/// What the tasks of a layer of placed things share (`runPlacingTask`): the style layers the trees or the lamps are
/// placed on, compiled once, and their source's tile URL
#[wasm_bindgen]
pub struct PlacingStyle {
    style: Rc<Style>,
    tiles: String,
    /// Its number among this worker's placing styles: a tile's layers are read once for each
    reader: u32,
}

#[wasm_bindgen]
impl PlacingStyle {
    /// The style layers `layers` (their JSON array) compiled, over the source of tile URL `tiles` (`{z}`, `{x}`,
    /// `{y}`)
    ///
    /// # Errors
    ///
    /// `layers` is not an array of style layers
    #[wasm_bindgen(constructor)]
    pub fn new(layers: &str, tiles: String) -> Result<PlacingStyle, JsError> {
        let style = Style::parse(layers).map_err(|e| JsError::new(&e.to_string()))?;
        let reader = NEXT_READER.replace(NEXT_READER.get() + 1);

        Ok(Self {
            style: Rc::new(style),
            tiles,
            reader,
        })
    }
}

/// The task of a layer of placed things (`isard_layers::city::placed::layer::PlacingTask`, `input` as the engine
/// started it): what it places in its tile, the trees and lamps over the features of `style`'s layers, as the engine
/// takes it (`layer::to_words`; nothing where the source has no tile). The tile is downloaded at `priority` or found
/// among those this worker keeps, its layers read once for every task of this style. `signal`: the task's
/// cancellation; `other`: the worker's reader of the tiles this module does not download
///
/// # Errors
///
/// `input` is not a placing task's, the tile could not be downloaded or is malformed, or the task was cancelled
#[wasm_bindgen(js_name = runPlacingTask, unchecked_return_type = "Promise<BigUint64Array<ArrayBuffer>>")]
pub fn run_placing_task(
    style: &PlacingStyle,
    input: &[u8],
    priority: FetchPriority,
    signal: web_sys::AbortSignal,
    other: js_sys::Function,
) -> js_sys::Promise {
    let (style, reader, tiles) = (Rc::clone(&style.style), style.reader, style.tiles.clone());
    let task = layer::PlacingTask::from_bytes(input);

    wasm_bindgen_futures::future_to_promise(async move {
        let task = task.map_err(|e| JsError::new(&e))?;
        let url = tiles
            .replace("{z}", &task.tile.z.to_string())
            .replace("{x}", &task.tile.x.to_string())
            .replace("{y}", &task.tile.y.to_string());
        let tile = source::tile(&url, priority, &signal, &other).await?;
        let layers = match task.source_layers() {
            Some(names) => tile.layers(FURNITURE_READER, |name| names.contains(&name)),
            None => tile.layers(reader, |name| style.layers.iter().any(|l| l.source_layer == name)),
        }
        .map_err(|e| JsError::new(&format!("isard: the vector tile {url}: {e}")))?;

        source::weigh(&url);

        let placed = layer::run(&task, &layers, Some(&style)).map_err(|e| JsError::new(&e))?;

        Ok(js_sys::BigUint64Array::from(&layer::to_words(&placed)[..]).into())
    })
}
