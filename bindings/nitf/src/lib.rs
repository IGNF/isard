//! The NITF module (`isard_nitf_bg.wasm`): the images of a NITF file as raster layers and the tiles of an image
//! (`nitf://<file>/<image>/{z}/{x}/{y}`) made from its blocks by `isard-layers`' `xyz::nitf`, the one reader of
//! isard (natively too), the file read whole through the page's or the worker's `fetch` (`isard-system::web`, with
//! the page's request rules). Out of the archives module, so that a `PMTiles` or `MBTiles` file never loads the
//! JPEG decoder of a NITF file's blocks: the page or a worker loads it with its first NITF file
//! (`cartography/nitf.ts`).

use isard_layers::xyz::nitf::{self, NitfTile};
use isard_system::web::{Browser, FetchPriority, rules};
use wasm_bindgen::prelude::*;

/// The images of the NITF file at `url` (absolute) as raster layers (`map.addNitf`, `isard_layers::xyz::nitf`), as
/// JSON: `layers`, those of the numbers `images` in their order, else all those with corners (the tiles' `url`
/// template, the `grid` and the `corners` of each), and `unread`, a sentence on those left out for their compression
/// (else null)
///
/// # Errors
///
/// `isard: <url>: …`: the file could not be read, is not a NITF file, or no image, or one asked for, is of a
/// compression isard reads
#[wasm_bindgen(js_name = nitfLayers)]
pub async fn nitf_layers(url: String, images: Option<Vec<usize>>) -> Result<String, JsError> {
    let failed = |error: String| JsError::new(&format!("isard: {url}: {error}"));
    let layers = nitf::layers(&Browser::new(None), &url, images.as_deref())
        .await
        .map_err(failed)?;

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
