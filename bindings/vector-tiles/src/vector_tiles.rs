//! The vector tiles module (`isard_vector_tiles_bg.wasm`): what the basemap workers run on the vector tiles, the
//! computations `isard-layers`'. It downloads them through the worker's `fetch` (`vector_tiles::download` over
//! `isard-system::web`, with the page's request rules: `setRequestHeaders`, `setUrlCheck`), and the images of the
//! style's raster sources (`downloadImage`). It reads them (`vector_tiles::mvt`, the one MVT reader of isard: `readVectorTile`, for
//! the workers' jobs not ported yet), and prepares those of `vectorTiles().vectors()` for the engine in one call
//! (`vector_tiles::prepare`: styled under a style compiled once, `VectorStyle`, cut to the tile and made ready for the
//! GPU: `prepareVectorTile`), or styles them alone when the style's paint changed (`styleVectorTile`). Its results stay
//! in the module's memory until freed: `columns` and `layout` say where, and JavaScript copies them out at once. The
//! page tells the workers where it is when a `VectorTiles` starts; a worker loads it with its first tile.

use isard_layers::city;
use isard_layers::maplibre_style;
use isard_layers::vector_tiles::prepare::{self, PreparedTile};
use isard_layers::vector_tiles::{download, mvt, styles};
use isard_system::web::{Body, Browser, rules};
use isard_system::{FetchError, Priority};
use wasm_bindgen::prelude::*;

/// A slice's pointer in the module's memory and its length in bytes (the module's addresses are 32-bit)
fn bytes_at<T>(slice: &[T]) -> [u32; 2] {
    [slice.as_ptr() as u32, size_of_val(slice) as u32]
}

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

/// The bytes of the vector tile at `url` (`download::download`: given up when its server hangs, an error status asked
/// again twice), at `priority`, aborted with `signal`: the browser's, never copied into the module; undefined when
/// there is no tile there or the page's rules refuse the URL
///
/// # Errors
///
/// `isard: <url>: HTTP <status>`, no answer, timed out, or aborted
#[wasm_bindgen(js_name = downloadVectorTile, unchecked_return_type = "Uint8Array<ArrayBuffer> | undefined")]
pub async fn download_vector_tile(
    url: String,
    priority: FetchPriority,
    signal: web_sys::AbortSignal,
) -> Result<JsValue, JsError> {
    let browser = Browser::new(Some(signal));
    let body = download::download(&browser, &browser, &url, priority.into()).await;

    downloaded(&url, body)
}

/// The image of the style's raster sources at `url` (`download::download_image`: asked once), at `priority`, aborted
/// with `signal`: the browser's `Blob`, for `createImageBitmap`; undefined when there is none there or the page's
/// rules refuse the URL
///
/// # Errors
///
/// `isard: <url>: HTTP <status>`, no answer, timed out, or aborted
#[wasm_bindgen(js_name = downloadImage, unchecked_return_type = "Blob | undefined")]
pub async fn download_image(
    url: String,
    priority: FetchPriority,
    signal: web_sys::AbortSignal,
) -> Result<JsValue, JsError> {
    let body = download::download_image(&Browser::new(Some(signal)), &url, priority.into()).await;

    downloaded(&url, body)
}

/// A download's body as the browser holds it, undefined for none, its error `isard: <url>: …`
fn downloaded(url: &str, body: Result<Option<Body>, FetchError>) -> Result<JsValue, JsError> {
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

/// The layers of a style `vectors()` draws, compiled once (`maplibre_style::Style`), numbered as its sublayers; given
/// to `prepareVectorTile` and `styleVectorTile`
#[wasm_bindgen]
pub struct VectorStyle {
    style: maplibre_style::Style,
}

#[wasm_bindgen]
impl VectorStyle {
    /// From the JSON of the style's layers
    ///
    /// # Errors
    ///
    /// The text is not JSON, or not a list of layers (`maplibre_style::Error`)
    #[wasm_bindgen(constructor)]
    pub fn new(layers: &str) -> Result<VectorStyle, JsError> {
        Ok(Self {
            style: maplibre_style::Style::parse(layers)?,
        })
    }

    /// The operators of its expressions isard does not know (they give no value)
    #[must_use]
    pub fn unsupported(&self) -> Vec<String> {
        self.style.unsupported.clone()
    }
}

/// Where a tile is: its level, column and row, the source's deepest level (a tile past it is cut from its tile there)
/// and the deepest the tiles are cut at
#[wasm_bindgen]
pub struct VectorTileAt {
    z: u8,
    x: u32,
    y: u32,
    source_max_zoom: u8,
    deepest: u8,
}

#[wasm_bindgen]
impl VectorTileAt {
    /// Its level, column, row, the source's deepest level and the deepest cut
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(z: u8, x: u32, y: u32, source_max_zoom: u8, deepest: u8) -> VectorTileAt {
        Self {
            z,
            x,
            y,
            source_max_zoom,
            deepest,
        }
    }
}

impl VectorTileAt {
    /// As the styles take it, with where 3D buildings stand (west, south, east, north each, degrees)
    fn styled<'a>(&self, covered: &'a [f64]) -> styles::TileAt<'a> {
        styles::TileAt {
            z: self.z,
            x: self.x,
            y: self.y,
            source_max_zoom: self.source_max_zoom,
            deepest: self.deepest,
            covered: covered.as_chunks::<4>().0,
        }
    }
}

/// The styles of a tile's features (`styles::style_tile`), restyled: read by JavaScript in two calls
#[wasm_bindgen]
pub struct StyledVectorTile {
    tile: styles::StyledTile,
}

#[wasm_bindgen]
impl StyledVectorTile {
    /// Its styles as the engine's `setVectorTileStyles` takes them (`isard_data::style::TileStyles::to_floats`)
    #[must_use]
    pub fn styles(&self) -> Vec<f32> {
        self.tile.styles.to_floats()
    }

    /// The names of the patterns its styles point at, by their index
    #[must_use]
    pub fn patterns(&self) -> Vec<String> {
        self.tile.styles.patterns.clone()
    }
}

/// The styles alone of a tile's features (the tile `at`, read from `bytes`: its tile of the source's deepest level past
/// it), as `vectors()` draws them under `style` (`styles::style_tile`), the same features as `prepareVectorTile`'s;
/// `covered`: where 3D buildings take the place of raised ones (west, south, east, north each, degrees)
///
/// # Errors
///
/// The tile is malformed (`mvt::Error`)
#[wasm_bindgen(js_name = styleVectorTile)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "a wasm-bindgen export: JavaScript hands its tile over"
)]
pub fn style_vector_tile(
    style: &VectorStyle,
    bytes: &[u8],
    at: VectorTileAt,
    covered: &[f64],
) -> Result<StyledVectorTile, JsError> {
    let at = at.styled(covered);
    let wanted = styles::source_layers(&style.style);
    let layers = if styles::reads_geometry(&style.style, &at) {
        mvt::decode(bytes, wanted)?
    } else {
        mvt::decode_without_geometry(bytes, wanted)?
    };

    Ok(StyledVectorTile {
        tile: styles::style_tile(&style.style, &layers, at),
    })
}

/// How a tile's buildings' roofs are made (`city::RoofMode`; the SDK's `RoofMode`)
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoofMode {
    /// From their data, flat without
    Data,
    /// From their data, generated from their outline without
    Generated,
    /// All flat
    Flat,
}

impl From<RoofMode> for city::RoofMode {
    fn from(mode: RoofMode) -> Self {
        match mode {
            RoofMode::Data => Self::Data,
            RoofMode::Generated => Self::Generated,
            RoofMode::Flat => Self::Flat,
        }
    }
}

/// The arrays of a prepared tile, by name, as `PreparedVectorTile::layout` gives them (the SDK views each by its name:
/// `decoding/basemap/geometry.ts`)
const PREPARED_ARRAYS: [&str; 21] = [
    "styles",
    "features",
    "sublayer",
    "fillPoints",
    "ringStart",
    "polygonStart",
    "fillFeature",
    "fillStart",
    "circlePoints",
    "circleFeature",
    "circleStart",
    "vertices",
    "indices",
    "fillRanges",
    "pieces",
    "lineTable",
    "lineRanges",
    "blocks",
    "blockIndices",
    "blockRanges",
    "bounds",
];

/// The names of a prepared tile's arrays, in the order `PreparedVectorTile::layout` says where they are
#[must_use]
#[wasm_bindgen(js_name = preparedVectorTileArrays)]
pub fn prepared_vector_tile_arrays() -> Vec<String> {
    PREPARED_ARRAYS.map(str::to_owned).to_vec()
}

/// A vector tile prepared for the engine (`prepare::PreparedTile`), its arrays in the module's memory until freed:
/// `layout` says where, and JavaScript copies them out at once (`decoding/basemap/geometry.ts`)
#[wasm_bindgen]
pub struct PreparedVectorTile {
    tile: PreparedTile,
    /// Its styles as the engine's `setVectorTileStyles` takes them (`TileStyles::to_floats`)
    styles: Vec<f32>,
    /// Per styled feature, its layer among `layerNames` and its index in that layer (`u32::MAX` and 0: a background)
    features: Vec<u32>,
    /// Per sublayer, the first and end of its top cap and of the rest of its prism; of its line pieces; of its
    /// blocks' indices
    fill_ranges: Vec<u32>,
    line_ranges: Vec<u32>,
    block_ranges: Vec<u32>,
    /// The extent of the tile's points: min x, min y, max x, max y
    bounds: [f64; 4],
}

impl PreparedVectorTile {
    /// Where its array `name` (one of `PREPARED_ARRAYS`) is: a pointer and a length in bytes
    fn array(&self, name: &str) -> [u32; 2] {
        let PreparedTile { cut, mesh, .. } = &self.tile;

        match name {
            "styles" => bytes_at(&self.styles),
            "features" => bytes_at(&self.features),
            "sublayer" => bytes_at(&cut.sublayer),
            "fillPoints" => bytes_at(&cut.fills.points),
            "ringStart" => bytes_at(&cut.fills.ring_start),
            "polygonStart" => bytes_at(&cut.fills.polygon_start),
            "fillFeature" => bytes_at(&cut.fills.feature),
            "fillStart" => bytes_at(&cut.fills.fill_start),
            "circlePoints" => bytes_at(&cut.circles.points),
            "circleFeature" => bytes_at(&cut.circles.feature),
            "circleStart" => bytes_at(&cut.circles.circle_start),
            "vertices" => bytes_at(&mesh.vertices),
            "indices" => bytes_at(&mesh.indices),
            "fillRanges" => bytes_at(&self.fill_ranges),
            "pieces" => bytes_at(&mesh.pieces),
            "lineTable" => bytes_at(&mesh.line_table),
            "lineRanges" => bytes_at(&self.line_ranges),
            "blocks" => bytes_at(&mesh.blocks),
            "blockIndices" => bytes_at(&mesh.block_indices),
            "blockRanges" => bytes_at(&self.block_ranges),
            "bounds" => bytes_at(&self.bounds),
            _ => [0, 0],
        }
    }
}

#[wasm_bindgen]
impl PreparedVectorTile {
    /// Where its arrays are in the module's memory (`vectorTilesMemory`), a pointer and a length in bytes each, in the
    /// order of their names (`preparedVectorTileArrays`):
    ///
    /// - `styles` (32-bit floats, `TileStyles::to_floats`), `features` (per styled feature its layer and index, 32-bit
    ///   integers), `sublayer` (per styled feature, 16-bit integers);
    /// - its polygons (`cut::Fills`): `fillPoints` (64-bit floats, Mercator, interleaved), `ringStart`,
    ///   `polygonStart`, `fillFeature`, `fillStart` (32-bit integers);
    /// - its circles (`cut::Circles`): `circlePoints` (64-bit floats), `circleFeature`, `circleStart` (32-bit
    ///   integers);
    /// - its mesh (`mesh::TileMesh`): `vertices` (24 bytes each), `indices`, `fillRanges` (per sublayer its top cap and
    ///   the rest of its prism, first and end each), `pieces` (36 bytes each), `lineTable` (feature and length of each
    ///   line, 32-bit floats), `lineRanges`, `blocks` (40 bytes each), `blockIndices`, `blockRanges` (32-bit integers),
    ///   `bounds` (64-bit floats: min x, min y, max x, max y).
    ///
    /// The pointers hold while the tile lives and nothing else runs in the module
    #[must_use]
    pub fn layout(&self) -> Vec<u32> {
        PREPARED_ARRAYS.iter().flat_map(|name| self.array(name)).collect()
    }
    /// The names of the patterns its styles point at, by their index
    #[must_use]
    pub fn patterns(&self) -> Vec<String> {
        self.tile.styled.styles.patterns.clone()
    }

    /// The names of the tile's layers read, which its features' layers number
    #[wasm_bindgen(js_name = layerNames)]
    #[must_use]
    pub fn layer_names(&self) -> Vec<String> {
        self.tile.layer_names.clone()
    }
}

/// A vector tile prepared for the engine in one call (`prepare::prepare`): the tile `at` read from `bytes` (its tile of
/// the source's deepest level past it; empty: its backgrounds alone), its features styled under `style`, cut to the
/// tile and made ready for the GPU; `covered`: where 3D buildings take the place of raised ones (west, south, east,
/// north each, degrees); `roofs`: how its buildings' roofs are made; `prism`: with the prisms its fills need over the
/// relief
///
/// # Errors
///
/// The tile is malformed (`mvt::Error`)
#[wasm_bindgen(js_name = prepareVectorTile)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "a wasm-bindgen export: JavaScript hands its tile over"
)]
pub fn prepare_vector_tile(
    style: &VectorStyle,
    bytes: &[u8],
    at: VectorTileAt,
    covered: &[f64],
    roofs: RoofMode,
    prism: bool,
) -> Result<PreparedVectorTile, JsError> {
    let tile = prepare::prepare(&style.style, bytes, at.styled(covered), roofs.into(), prism)?;
    let features = tile
        .styled
        .features
        .iter()
        .flat_map(|f| match f.source {
            styles::Source::Feature { layer, feature } => [layer, feature],
            styles::Source::Background => [u32::MAX, 0],
        })
        .collect();
    let mesh = &tile.mesh;
    let pairs = |ranges: &[(u32, u32)]| ranges.iter().flat_map(|&(a, b)| [a, b]).collect();

    Ok(PreparedVectorTile {
        styles: tile.styled.styles.to_floats(),
        features,
        fill_ranges: mesh
            .fill_ranges
            .iter()
            .flat_map(|&[(a, b), (c, d)]| [a, b, c, d])
            .collect(),
        line_ranges: pairs(&mesh.line_ranges),
        block_ranges: pairs(&mesh.block_ranges),
        bounds: [mesh.min.x, mesh.min.y, mesh.max.x, mesh.max.y],
        tile,
    })
}
