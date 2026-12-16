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

use isard_layers::city::placed::layer;
use isard_layers::labels::tile::TileLabels;
use isard_layers::maplibre_style::Style;
use isard_layers::vector_tiles::{mvt, task};
use isard_layers::xyz::download;
use isard_system::FetchError;
use isard_system::web::{Browser, FetchPriority, rules};
use std::rc::Rc;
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
/// page hands to the engine as it is (`decoding/basemap/geometry.ts`), the names of the patterns its styles point
/// at, whose places in the icon atlas the page gives with it, and its labels, which the page gives its labels layer
#[wasm_bindgen]
pub struct PreparedVectorTile {
    packed: Vec<u64>,
    patterns: Vec<String>,
    labels: TileLabels,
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

/// Its labels (`labels::tile::TileLabels`), copied out of the module's memory by each getter
#[wasm_bindgen]
impl PreparedVectorTile {
    /// Each label's style layer
    #[must_use]
    pub fn layers(&self) -> Vec<u32> {
        self.labels.layers.clone()
    }

    /// Their anchors (Mercator x, y)
    #[must_use]
    pub fn anchors(&self) -> Vec<f64> {
        self.labels.anchors.clone()
    }

    /// Their texts' collision boxes
    #[must_use]
    pub fn boxes(&self) -> Vec<f32> {
        self.labels.boxes.clone()
    }

    /// Their styles
    #[must_use]
    pub fn styles(&self) -> Vec<f32> {
        self.labels.styles.clone()
    }

    /// Their quads, the icons' then the glyphs', each naming its glyph or its image
    #[must_use]
    pub fn quads(&self) -> Vec<f32> {
        self.labels.quads.clone()
    }

    /// The lines their texts follow
    #[must_use]
    pub fn paths(&self) -> Vec<f64> {
        self.labels.paths.clone()
    }

    /// The fonts the glyph quads name
    #[must_use]
    pub fn fonts(&self) -> Vec<String> {
        self.labels.fonts.clone()
    }

    /// The glyphs the quads name: font number, code point, width, height each
    #[must_use]
    pub fn glyphs(&self) -> Vec<u32> {
        self.labels.glyphs.clone()
    }

    /// Their bitmaps one after the other
    #[must_use]
    pub fn bitmaps(&self) -> Vec<u8> {
        self.labels.bitmaps.clone()
    }

    /// Each label's place in its source tile's labels
    #[must_use]
    pub fn ranks(&self) -> Vec<u32> {
        self.labels.ranks.clone()
    }

    /// Each label's icon, its number in `icons` (-1: none)
    #[must_use]
    #[wasm_bindgen(js_name = labelIcons)]
    pub fn label_icons(&self) -> Vec<i32> {
        self.labels.label_icons.clone()
    }

    /// The sprite's images the icons show
    #[must_use]
    pub fn icons(&self) -> Vec<String> {
        self.labels.icons.clone()
    }
}

/// The task of a vector tile (`task::run_labelled`, the one the native threads run too): the tile `input` names, read
/// from `source` (its source tile's bytes; empty: its backgrounds alone) under `style`, cut, made ready for the GPU and
/// packed, with its labels; or its features' styles alone packed when the task restyles it. `covered`: where 3D
/// buildings take the place of raised ones (west, south, east, north each, degrees). The glyph ranges its labels lack
/// are fetched first (the worker's first tiles of a font), through the worker's `fetch`, and the tile run again
///
/// # Errors
///
/// `input` is not a vector tile task's, the tile is malformed, or it names a newer style than `style`
#[wasm_bindgen(js_name = runVectorTileTask, unchecked_return_type = "Promise<PreparedVectorTile>")]
pub fn run_vector_tile_task(
    style: &VectorTileTaskStyle,
    input: &[u8],
    source: &[u8],
    covered: &[f64],
) -> js_sys::Promise {
    let first = task::VectorTileTask::from_bytes(input).and_then(|task| {
        let covered = covered.as_chunks::<4>().0;

        task::run_labelled((&*style.style, style.version), &task, source, covered).map(|done| (task, done))
    });
    let (style, version) = (Rc::clone(&style.style), style.version);
    let again = match &first {
        Ok((_, (.., missing))) if !missing.is_empty() => Some((source.to_vec(), covered.to_vec())),
        _ => None,
    };

    wasm_bindgen_futures::future_to_promise(async move {
        let (task, (packed, patterns, labels, missing)) = first.map_err(|e| JsError::new(&e))?;
        let (Some(l), Some((source, covered))) = (&style.labels, again) else {
            return Ok(PreparedVectorTile {
                packed,
                patterns,
                labels,
            }
            .into());
        };
        let browser = Browser::new(None);

        l.glyphs.load(&browser, &browser, &missing).await;

        let (packed, patterns, labels, _) =
            task::run_labelled((&style, version), &task, &source, covered.as_chunks::<4>().0)
                .map_err(|e| JsError::new(&e))?;

        Ok(PreparedVectorTile {
            packed,
            patterns,
            labels,
        }
        .into())
    })
}

/// The input of the task of the plain tile `z`, `x`, `y` under the style's `version` (`task::VectorTileTask::of_tile`):
/// the labels of a source whose layers are not drawn, asked by the page for the tiles it shows
#[wasm_bindgen(js_name = vectorTileTaskInput)]
#[must_use]
pub fn vector_tile_task_input(version: u32, z: u8, x: u32, y: u32) -> Vec<u8> {
    task::VectorTileTask::of_tile(version, (z, x, y)).to_bytes().into_vec()
}

/// The style layers things are placed on (`PlacingTask.place`: the trees', the lamps'): a renderer's, compiled once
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

/// A task of a layer of placed things (`isard_layers::city::placed::layer::PlacingTask`, its input as the engine
/// started it): what to place in which tile
#[wasm_bindgen]
pub struct PlacingTask {
    task: layer::PlacingTask,
}

#[wasm_bindgen]
impl PlacingTask {
    /// The task of input `input`
    ///
    /// # Errors
    ///
    /// `input` is not a placing task's
    #[wasm_bindgen(constructor)]
    pub fn new(input: &[u8]) -> Result<PlacingTask, JsError> {
        let task = layer::PlacingTask::from_bytes(input).map_err(|e| JsError::new(&e))?;

        Ok(Self { task })
    }

    /// Its tile's level, column and row
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn tile(&self) -> Vec<u32> {
        let tile = self.task.tile;

        vec![u32::from(tile.z), tile.x, tile.y]
    }

    /// The source layers of the tile it reads; undefined: the style's
    #[wasm_bindgen(getter, js_name = sourceLayers)]
    #[must_use]
    pub fn source_layers(&self) -> Option<Vec<String>> {
        self.task
            .source_layers()
            .map(|layers| layers.iter().copied().map(String::from).collect())
    }

    /// What it places in vector tile `read` (its source layers kept), the trees and lamps over the features of
    /// `style`'s layers: its output, as the engine takes it (`layer::to_words`)
    ///
    /// # Errors
    ///
    /// Never: the style is given
    pub fn place(&self, read: &VectorTile, style: &PlacingStyle) -> Result<Box<[u64]>, JsError> {
        let placed = layer::run(&self.task, &read.layers, Some(&style.style)).map_err(|e| JsError::new(&e))?;

        Ok(layer::to_words(&placed))
    }
}
