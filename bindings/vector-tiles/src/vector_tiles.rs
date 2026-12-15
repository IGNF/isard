//! The vector tiles module (`isard_vector_tiles_bg.wasm`): what the basemap workers run on the vector tiles, the
//! computations `isard-layers`'. It downloads them through the worker's `fetch` (`xyz::download` over
//! `isard-system::web`, with the page's request rules: `setRequestHeaders`, `setUrlCheck`). It reads them
//! (`vector_tiles::mvt`, the one MVT reader of isard: `readVectorTile`, for the workers' jobs not ported yet), and
//! prepares those of `vectorTiles().vectors()` for the engine in one call (`vector_tiles::task`: styled under the style
//! the engine broadcast, `VectorTileTaskStyle`, cut to the tile and made ready for the GPU: `runVectorTileTask`; or
//! their styles alone when the task restyles a tile, the style's paint changed). It places the trees, street lamps and
//! street furniture of a tile (`city::placed`: `placeTrees`, `placeLamps`, `placeFurniture`). Its results stay in the module's memory until
//! freed: `columns` and `layout` say where, and JavaScript copies them out at once. The
//! page tells the workers where it is when a `VectorTiles` starts; a worker loads it with its first tile.

use isard_layers::city::placed::{Placed, furniture, lamps, trees};
use isard_layers::maplibre_style::Style;
use isard_layers::vector_tiles::{mvt, task};
use isard_layers::xyz::download;
use isard_map::camera::tiles::TileId;
use isard_system::FetchError;
use isard_system::web::{Browser, FetchPriority, rules};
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
    /// Keeps only its layers named in `names`, the others dropped: what the worker keeps of a tile it read for the
    /// things it places in it (`placeTrees`, `placeLamps`, `placeFurniture`), placed from this one reading
    #[wasm_bindgen(js_name = keepLayers)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: its list of names is handed over as owned strings"
    )]
    pub fn keep_layers(&mut self, names: Vec<String>) {
        let layers = std::mem::take(&mut self.layers);
        let key_text = std::mem::take(&mut self.key_text);
        let value_text = std::mem::take(&mut self.value_text);

        for ((layer, keys), values) in layers.into_iter().zip(key_text).zip(value_text) {
            if names.contains(&layer.name) {
                self.layers.push(layer);
                self.key_text.push(keys);
                self.value_text.push(values);
            }
        }
    }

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

/// The style layers things are placed on (`placeTrees`, `placeLamps`): a renderer's, compiled once
#[wasm_bindgen]
pub struct PlacingStyle {
    style: Style,
}

#[wasm_bindgen]
impl PlacingStyle {
    /// The style layers `layers` (their JSON array) compiled
    ///
    /// # Errors
    ///
    /// `layers` is not an array of style layers
    #[wasm_bindgen(constructor)]
    pub fn new(layers: &str) -> Result<PlacingStyle, JsError> {
        let style = Style::parse(layers).map_err(|e| JsError::new(&e.to_string()))?;

        Ok(Self { style })
    }
}

/// The things placed as the page takes them: per thing its longitude, latitude, scale, heading (degrees), rank and
/// kind
fn numbers(placed: &[Placed]) -> Vec<f64> {
    placed
        .iter()
        .flat_map(|p| [p.lon, p.lat, p.scale, p.heading, p.rank, f64::from(p.kind)])
        .collect()
}

/// The trees of vector tile `read` (tile `z`/`x`/`y`) over the features of `style`'s layers, `spacing` metres apart on
/// each layer, at most about `max_trees` (`placed::trees::trees`), six numbers each (`numbers`)
///
/// # Errors
///
/// `tile` is not a level, a column and a row
#[wasm_bindgen(js_name = placeTrees)]
pub fn place_trees(
    style: &PlacingStyle,
    read: &VectorTile,
    tile: &[u32],
    spacing: &[f64],
    max_trees: u32,
) -> Result<Vec<f64>, JsError> {
    Ok(numbers(&trees::trees(
        &read.layers,
        &style.style,
        tile_id(tile)?,
        spacing,
        max_trees as usize,
    )))
}

/// The street lamps of vector tile `read` along the lines of `style`'s layers, `spacing` metres apart, at most
/// `max_lamps` (`placed::lamps::lamps`), six numbers each (`numbers`)
///
/// # Errors
///
/// `tile` is not a level, a column and a row
#[wasm_bindgen(js_name = placeLamps)]
pub fn place_lamps(
    style: &PlacingStyle,
    read: &VectorTile,
    tile: &[u32],
    spacing: f64,
    max_lamps: u32,
) -> Result<Vec<f64>, JsError> {
    Ok(numbers(&lamps::lamps(
        &read.layers,
        &style.style,
        tile_id(tile)?,
        spacing,
        max_lamps as usize,
    )))
}

/// The street furniture of vector tile `read` (OpenMapTiles' layers: `furnitureLayers`), at most `max_objects`
/// (`placed::furniture::furniture`), six numbers each (`numbers`)
///
/// # Errors
///
/// `tile` is not a level, a column and a row
#[wasm_bindgen(js_name = placeFurniture)]
pub fn place_furniture(read: &VectorTile, tile: &[u32], max_objects: u32) -> Result<Vec<f64>, JsError> {
    Ok(numbers(&furniture::furniture(
        &read.layers,
        tile_id(tile)?,
        max_objects as usize,
    )))
}

/// The layers of a tile the street furniture is placed from (`placed::furniture::LAYERS`)
#[wasm_bindgen(js_name = furnitureLayers)]
#[must_use]
pub fn furniture_layers() -> Vec<String> {
    furniture::LAYERS.map(String::from).to_vec()
}

/// A tile of its level, column and row
fn tile_id(tile: &[u32]) -> Result<TileId, JsError> {
    let &[z, x, y] = tile else {
        return Err(JsError::new("a tile is its level, column and row"));
    };

    Ok(TileId::new(z as u8, x, y))
}
