//! The vector tiles module (`isard_vector_tiles_bg.wasm`): what the basemap workers run on the vector tiles, the
//! computations `isard-layers`'. It downloads them through the worker's `fetch` (`xyz::download` over
//! `isard-system::web`, with the page's request rules: `setRequestHeaders`, `setUrlCheck`). It reads them
//! (`vector_tiles::mvt`, the one MVT reader of isard: `readVectorTile`, for the workers' jobs not ported yet), and
//! prepares those of `vectorTiles().vectors()` for the engine in one call (`vector_tiles::task`: styled under the style
//! the engine broadcast, `VectorTileTaskStyle`, cut to the tile and made ready for the GPU: `runVectorTileTask`; or
//! their styles alone when the task restyles a tile, the style's paint changed). Its results stay in the module's memory until
//! freed: `columns` and `layout` say where, and JavaScript copies them out at once. The
//! page tells the workers where it is when a `VectorTiles` starts; a worker loads it with its first tile.

use isard_layers::vector_tiles::{mvt, task};
use isard_layers::xyz::{archive, download};
use isard_system::web::{Browser, rules};
use isard_system::{FetchError, Priority};
use wasm_bindgen::prelude::*;

/// A slice's pointer and its length in its own elements
fn elements_at<T>(slice: &[T]) -> [u32; 2] {
    [slice.as_ptr() as u32, slice.len() as u32]
}

/// A vector tile read (`mvt::decode`), every layer of it, its columns (`mvt::TileLayer`) left in the module's memory:
/// `columns` says where each is, and JavaScript copies them out at once (`data/mvt.ts`), a few calls a tile whatever
/// its number of layers
#[wasm_bindgen]
pub struct VectorTile {
    layers: Vec<mvt::TileLayer>,
    /// Per layer, its keys' and its values' ranges of text in UTF-16 code units (`utf16_ranges`)
    key_text: Vec<Vec<u32>>,
    value_text: Vec<Vec<u32>>,
}

/// The words `columns` gives per layer, after the number of layers
const LAYER_WORDS: usize = 25;

#[wasm_bindgen]
impl VectorTile {
    /// Where the columns are in the module's memory (`vectorTilesMemory`), as 32-bit words: the number of layers, then
    /// per layer (`LAYER_WORDS` words) its extent and, as a pointer and a length each, in this order:
    ///
    /// - bytes: its name (UTF-8), its text (the keys and string values, UTF-8: decoded at once, each a slice of it),
    ///   per feature its geometry type (0 not said, 1 point, 2 line, 3 polygon), per value its type (0 a string,
    ///   1 a number, 2 a boolean);
    /// - 32-bit integers: its points (x then y, one feature's after the other); per point list its first point and the
    ///   end; per feature its first point list and the end; the properties (a key's index then a value's); per
    ///   feature its first property and the end; per key and per value the start and end of its text, in UTF-16 code
    ///   units (the indices of the JavaScript string; empty for a number or a boolean);
    /// - 64-bit floats: per value its number (a boolean's 0 or 1).
    ///
    /// The pointers hold while the tile lives and nothing else runs in the module
    #[must_use]
    pub fn columns(&self) -> Vec<u32> {
        let mut words = Vec::with_capacity(1 + LAYER_WORDS * self.layers.len());

        words.push(self.layers.len() as u32);
        for (l, layer) in self.layers.iter().enumerate() {
            words.push(layer.extent);
            words.extend(elements_at(layer.name.as_bytes()));
            words.extend(elements_at(layer.text().as_bytes()));
            words.extend(elements_at(layer.geometry_types()));
            words.extend(elements_at(layer.value_types()));
            words.extend(elements_at(layer.points().as_flattened()));
            words.extend(elements_at(layer.point_list_start()));
            words.extend(elements_at(layer.feature_list_start()));
            words.extend(elements_at(layer.tags().as_flattened()));
            words.extend(elements_at(layer.feature_tag_start()));
            words.extend(elements_at(&self.key_text[l]));
            words.extend(elements_at(&self.value_text[l]));
            words.extend(elements_at(layer.value_numbers()));
        }

        words
    }
}

/// The module's memory, where `VectorTile::columns` and `PreparedVectorTile::layout` point (made anew when the module
/// is, after a trap)
#[must_use]
#[wasm_bindgen(js_name = vectorTilesMemory, unchecked_return_type = "WebAssembly.Memory")]
pub fn vector_tiles_memory() -> JsValue {
    wasm_bindgen::memory()
}

/// Ranges of `text` in bytes, in ascending order, as ranges in UTF-16 code units: the indices of the same text once
/// JavaScript decodes it into a string. A character takes one code unit, two from four bytes of UTF-8 up
fn utf16_ranges(text: &str, ranges: &[[u32; 2]]) -> Vec<u32> {
    if text.is_ascii() {
        return ranges.as_flattened().to_vec();
    }

    let bytes = text.as_bytes();
    // The bytes read so far, and the code units they make
    let (mut byte, mut unit) = (0, 0);

    ranges
        .as_flattened()
        .iter()
        .map(|&end| {
            let read = bytes.get(byte..end as usize).unwrap_or_default();

            unit += read
                .iter()
                .map(|&b| u32::from(b & 0xc0 != 0x80) + u32::from(b >= 0xf0))
                .sum::<u32>();
            byte = end as usize;

            unit
        })
        .collect()
}

/// A request's Fetch Priority, as the page names it (`"high"`, `"low"`, `"auto"`)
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

/// The bytes of the tile at `url` (`download::download`: given up when its server hangs, an error status asked again
/// twice; a tile of a `PMTiles` archive or an `MBTiles` file, `pmtiles://<file>/{z}/{x}/{y}`, read from it by range
/// requests and decompressed), at `priority`, aborted with `signal`: a downloaded body is the browser's, never copied
/// into the module; undefined when there is no tile there or the page's rules refuse the URL
///
/// # Errors
///
/// `isard: <url>: HTTP <status>`, no answer, timed out, aborted, or a file that could not be read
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

/// What the file of tiles at `url` (`pmtiles://<file>` or `mbtiles://<file>`) holds: `tileType` (`mvt`, `png`,
/// `jpeg`, `webp`, `avif` or `unknown`), its shallowest and deepest levels, and its JSON metadata as text (a `PMTiles`
/// archive's own; an `MBTiles` file's `metadata` table as an object of strings)
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, the file could not be read, or is not of its kind
#[wasm_bindgen(
    js_name = describeArchive,
    unchecked_return_type = "{ tileType: string; minZoom: number; maxZoom: number; metadata: string }"
)]
pub async fn describe_archive(url: String) -> Result<JsValue, JsError> {
    let browser = Browser::new(None);
    let description = archive::describe(&browser, &url)
        .await
        .map_err(|error| JsError::new(&format!("isard: {url}: {error}")))?;
    let object = js_sys::Object::new();
    let set = |key: &str, value: JsValue| js_sys::Reflect::set(&object, &JsValue::from_str(key), &value);

    set("tileType", description.tile_type.into())
        .and_then(|_| set("minZoom", description.zooms.0.into()))
        .and_then(|_| set("maxZoom", description.zooms.1.into()))
        .and_then(|_| set("metadata", description.metadata.into()))
        .map_err(|_| JsError::new("isard: an archive's description could not be made"))?;

    Ok(object.into())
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

/// A vector tile read, every layer of it
///
/// # Errors
///
/// The tile is malformed (`mvt::Error`): none of it is read
#[wasm_bindgen(js_name = readVectorTile)]
pub fn read_vector_tile(bytes: &[u8]) -> Result<VectorTile, JsError> {
    let layers = mvt::decode(bytes, |_| true)?;
    let utf16 = |ranges: fn(&mvt::TileLayer) -> &[[u32; 2]]| {
        layers
            .iter()
            .map(|layer| utf16_ranges(layer.text(), ranges(layer)))
            .collect()
    };

    Ok(VectorTile {
        key_text: utf16(mvt::TileLayer::key_text),
        value_text: utf16(mvt::TileLayer::value_text),
        layers,
    })
}

/// A vector tile prepared for the engine (`prepare::PreparedTile`), packed into one buffer (`packed::pack`) that the
/// page hands to the engine as it is (`decoding/basemap/geometry.ts`), and the names of the patterns its styles point
/// at, whose places in the icon atlas the page gives with it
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
    style: task::TaskStyle,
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
            style: task::TaskStyle::read(bytes).map_err(|e| JsError::new(&e))?,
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

/// The task of a vector tile (`task::run`, the one the native threads run too): the tile `input` names, read from
/// `source` (its source tile's bytes; empty: its backgrounds alone) under `style`, cut, made ready for the GPU and
/// packed, or its features' styles alone packed when the task restyles it; `covered`: where 3D buildings take the place of raised ones (west, south, east, north each, degrees)
///
/// # Errors
///
/// `input` is not a vector tile task's, the tile is malformed, or it names a newer style than `style`
#[wasm_bindgen(js_name = runVectorTileTask)]
pub fn run_vector_tile_task(
    style: &VectorTileTaskStyle,
    input: &[u8],
    source: &[u8],
    covered: &[f64],
) -> Result<PreparedVectorTile, JsError> {
    let task = task::VectorTileTask::from_bytes(input).map_err(|e| JsError::new(&e))?;
    let (packed, patterns) = task::run((&style.style, style.version), &task, source, covered.as_chunks::<4>().0)
        .map_err(|e| JsError::new(&e))?;

    Ok(PreparedVectorTile { packed, patterns })
}
