//! The archives module (`isard_archives_bg.wasm`): the tiles of a `PMTiles` archive or an `MBTiles` file
//! (`pmtiles://<file>/{z}/{x}/{y}`, `mbtiles://…`) and of a NITF file's images (`nitf://<file>/<image>/{z}/{x}/{y}`,
//! `isard-layers`' `xyz::nitf`, the file read whole), read in place by range requests through the page's or the
//! worker's `fetch` (`isard-system::web`, with the page's request rules) and decompressed, by `isard-layers`'
//! `xyz::archive`, the one reader of isard (natively too). Out of the vector tiles module, which every vector map
//! loads: the page or a basemap worker loads it with its first file (`cartography/archives.ts`).

use isard_layers::vector_tiles::basic_style::basic_style;
use isard_layers::xyz::archive::{self, ArchivedTile};
use isard_layers::xyz::nitf::{self, NitfTile};
use isard_system::web::{Browser, FetchPriority, rules};
use wasm_bindgen::prelude::*;

/// The bytes of the tile of a file at `url` (`pmtiles://<file>/{z}/{x}/{y}` or `mbtiles://…`), decompressed, read at
/// `priority`, aborted with `signal`; undefined where the file has no tile
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, the file could not be read, or is not of its kind
#[wasm_bindgen(js_name = readArchiveTile, unchecked_return_type = "Uint8Array<ArrayBuffer> | undefined")]
pub async fn read_archive_tile(
    url: String,
    priority: FetchPriority,
    signal: web_sys::AbortSignal,
) -> Result<JsValue, JsError> {
    let tile = ArchivedTile::of_url(&url)
        .ok_or_else(|| JsError::new(&format!("isard: {url}: not a pmtiles:// or mbtiles:// tile URL")))?;
    let bytes = archive::tile(&Browser::new(Some(signal)), &tile, priority.into())
        .await
        .map_err(|error| JsError::new(&format!("isard: {url}: {error}")))?;

    Ok(bytes.map_or(JsValue::UNDEFINED, |bytes| js_sys::Uint8Array::from(&bytes[..]).into()))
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
    let description = archive::describe(&Browser::new(None), &url)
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

/// What the file of tiles at `url` (`pmtiles://<file>` or `mbtiles://<file>`, absolute) is added to a map as
/// (`map.addPmtiles`, `map.addMbtiles`, `archive::layer`): `vector` tiles or images, the levels of its tiles, its
/// credits as text, and the plain style of its vector layers (`basicStyle`, its source the file), as JSON
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, the file could not be read, or is not of its kind
#[wasm_bindgen(
    js_name = archiveLayer,
    unchecked_return_type = "{ vector: boolean; minZoom: number; maxZoom: number; attribution: string | undefined; style: string }"
)]
pub async fn archive_layer(url: String) -> Result<JsValue, JsError> {
    let layer = archive::describe(&Browser::new(None), &url)
        .await
        .map_err(|error| JsError::new(&format!("isard: {url}: {error}")))?
        .layer();
    let source = serde_json::Map::from_iter([("url".to_owned(), serde_json::Value::from(url.as_str()))]);
    let style = basic_style(&source, &layer.layers).to_string();
    let object = js_sys::Object::new();
    let set = |key: &str, value: JsValue| js_sys::Reflect::set(&object, &JsValue::from_str(key), &value);

    set("vector", layer.vector.into())
        .and_then(|_| set("minZoom", layer.zooms.0.into()))
        .and_then(|_| set("maxZoom", layer.zooms.1.into()))
        .and_then(|_| set("attribution", layer.attribution.into()))
        .and_then(|_| set("style", style.into()))
        .map_err(|_| JsError::new("isard: an archive's layer could not be made"))?;

    Ok(object.into())
}

/// The images of the NITF file at `url` (absolute) as raster layers (`map.addNitf`, `isard_layers::xyz::nitf`), as
/// JSON: for each image of the file, in its order, its tiles' `url` template, its `grid` and its `corners`; null for
/// an image without corners
///
/// # Errors
///
/// `isard: <url>: …`: the file could not be read, or is not a NITF file
#[wasm_bindgen(js_name = nitfLayers)]
pub async fn nitf_layers(url: String) -> Result<String, JsError> {
    let failed = |error: String| JsError::new(&format!("isard: {url}: {error}"));
    let layers = nitf::layers(&Browser::new(None), &url).await.map_err(failed)?;

    serde_json::to_string(&layers).map_err(|error| failed(error.to_string()))
}

/// The tile of an image of a NITF file at `url` (`nitf://<file>/<image>/{z}/{x}/{y}`) as a BMP picture, made from
/// the image's blocks (the file read whole at `priority`, once, aborted with `signal`); undefined past the image
///
/// # Errors
///
/// `isard: <url>: …`: not such a URL, the file could not be read, or is not a NITF file
#[wasm_bindgen(js_name = readNitfTile, unchecked_return_type = "Uint8Array<ArrayBuffer> | undefined")]
pub async fn read_nitf_tile(
    url: String,
    priority: FetchPriority,
    signal: web_sys::AbortSignal,
) -> Result<JsValue, JsError> {
    let tile = NitfTile::of_url(&url).ok_or_else(|| JsError::new(&format!("isard: {url}: not a nitf:// tile URL")))?;
    let picture = nitf::tile(&Browser::new(Some(signal)), &tile, priority.into())
        .await
        .map_err(|error| JsError::new(&format!("isard: {url}: {error}")))?;

    Ok(picture.map_or(JsValue::UNDEFINED, |bytes| js_sys::Uint8Array::from(&bytes[..]).into()))
}

/// A plain MapLibre style, as JSON, for vector tiles known only by their layers' names: `source` the JSON of its
/// vector source's fields (`url`, or `tiles`, `minzoom`, `maxzoom`)
///
/// # Errors
///
/// `isard: …`: `source` is not a JSON object
#[wasm_bindgen(js_name = basicStyle)]
#[expect(clippy::needless_pass_by_value, reason = "wasm-bindgen takes lists of texts owned")]
pub fn basic_style_of(source: &str, layers: Vec<String>) -> Result<String, JsError> {
    let serde_json::Value::Object(source) = serde_json::from_str(source)
        .map_err(|error| JsError::new(&format!("isard: a basic style's source: {error}")))?
    else {
        return Err(JsError::new("isard: a basic style's source is not an object"));
    };

    Ok(basic_style(&source, &layers).to_string())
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
