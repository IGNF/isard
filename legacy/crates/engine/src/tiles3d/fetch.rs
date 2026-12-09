//! The downloads of a 3D Tiles layer: files fetched here, images decoded by the browser, tiles handed to the worker
//! pool; reading the objects the workers deliver

use crate::host::web::{REFUSED, priority as fetch_priority_of};
use isard_layers::city::tiles3d::content::Mesh;
use isard_system::web::rules;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// Property `key` of a JavaScript object, undefined when missing or not an object
#[must_use]
pub fn js_get(target: &JsValue, key: &str) -> JsValue {
    js_sys::Reflect::get(target, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

/// Property `key` of a JavaScript object as an array, empty when missing or not one
#[must_use]
pub fn get_array(target: &JsValue, key: &str) -> js_sys::Array {
    js_get(target, key).dyn_into().unwrap_or_default()
}

/// Asks the worker pool for a tile; None if the loader cannot take it. `priority`: the Fetch Priority for the
/// worker's download (`"high"`, `"low"`), a sixth argument a loader may ignore; `quantized`: its vertices quantized
/// (`isard_graphic_engine::renderer::meshes::vertices::Quantization`, a 3D Tiles layer's tile), a seventh; `compressed`: its opaque images
/// compressed for the GPU (`tiles3d::texture`), an eighth
#[must_use]
pub fn load_in_worker(
    loader: &JsValue,
    id: u32,
    url: &str,
    transform: &glam::DMat4,
    (y_up, reload, quantized, compressed): (bool, bool, bool, bool),
    priority: &str,
) -> Option<js_sys::Promise> {
    let load: js_sys::Function = js_get(loader, "load").dyn_into().ok()?;
    let args = js_sys::Array::of5(
        &JsValue::from(id),
        &JsValue::from_str(url),
        &js_sys::Float64Array::from(&transform.to_cols_array()[..]),
        &JsValue::from_bool(y_up),
        &JsValue::from_bool(reload),
    );

    args.push(&JsValue::from_str(priority));
    args.push(&JsValue::from_bool(quantized));
    args.push(&JsValue::from_bool(compressed));

    load.apply(loader, &args).ok()?.dyn_into().ok()
}

/// Stops a request of the worker pool (its `abort(id)`), if the loader has one
pub fn abort_in_worker(loader: &JsValue, id: u32) {
    if let Ok(abort) = js_get(loader, "abort").dyn_into::<js_sys::Function>() {
        let _ = abort.call1(loader, &JsValue::from(id));
    }
}

/// Releases the decoded images of a tile that will not be uploaded (`ImageBitmap::close`)
pub fn close(images: Vec<Option<web_sys::ImageBitmap>>) {
    for image in images.into_iter().flatten() {
        image.close();
    }
}

/// Releases the bitmaps of a tile a worker decoded that will not be uploaded: `{ primitives: [{ bitmap }] }`
pub fn close_decoded(tile: &JsValue) {
    for primitive in get_array(tile, "primitives").iter() {
        if let Ok(bitmap) = js_get(&primitive, "bitmap").dyn_into::<web_sys::ImageBitmap>() {
            bitmap.close();
        }
    }
}

/// Decodes the images of a mesh off the main thread (`createImageBitmap`), each once (`Mesh::images`)
pub async fn decode_images(mesh: &Mesh) -> Vec<Option<web_sys::ImageBitmap>> {
    let mut out = Vec::new();

    for (bytes, mime) in &mesh.images {
        out.push(decode_image(bytes, mime).await.ok());
    }

    out
}

/// An encoded image of media type `mime` decoded by the browser off the main thread (`createImageBitmap`), its alpha
/// not premultiplied
///
/// # Errors
///
/// No window, or bytes the browser could not decode
pub async fn decode_image(bytes: &[u8], mime: &str) -> Result<web_sys::ImageBitmap, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let options = web_sys::BlobPropertyBag::new();

    options.set_type(mime);

    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)?;
    let bitmap_options = web_sys::ImageBitmapOptions::new();

    bitmap_options.set_premultiply_alpha(web_sys::PremultiplyAlpha::None);

    let bitmap =
        JsFuture::from(window.create_image_bitmap_with_blob_and_image_bitmap_options(&blob, &bitmap_options)?).await?;

    bitmap.dyn_into()
}

/// Fetches a file; `priority`: the Fetch Priority (`"high"` for the root tileset and the first tiles of a frame,
/// `"low"` for the rest: a tileset server can be slow, ~15 s per cold file in Lille, and must not hold the basemap
/// back)
///
/// # Errors
///
/// The request refused (outside the allowed origins), failed or answered with an error status
pub async fn fetch_bytes(
    url: &str,
    signal: Option<&web_sys::AbortSignal>,
    reload: bool,
    priority: &str,
) -> Result<Vec<u8>, JsValue> {
    if !rules::allowed_url(url) {
        return Err(JsValue::from_str(REFUSED));
    }

    let window = web_sys::window().ok_or("no window")?;
    let init = web_sys::RequestInit::new();

    init.set_signal(signal);
    rules::fetch_priority(&init, fetch_priority_of(priority));
    if let Some(headers) = rules::headers(url)? {
        init.set_headers(&headers);
    }
    if reload {
        init.set_cache(web_sys::RequestCache::Reload);
    }

    let response: web_sys::Response = JsFuture::from(window.fetch_with_str_and_init(url, &init))
        .await?
        .dyn_into()?;

    if !response.ok() {
        return Err(JsValue::from(response.status()));
    }

    let buffer = JsFuture::from(response.array_buffer()?).await?;

    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

/// Fetches `length` bytes of a file from `start` (an HTTP range request, as point clouds are read). A server that
/// ignores the range (200 for more than asked) is an error, its body not read: a whole point cloud is gigabytes
///
/// # Errors
///
/// The request refused, failed, answered with an error status, or a server ignoring the range
pub async fn fetch_range(url: &str, start: u64, length: u64, priority: &str) -> Result<Vec<u8>, String> {
    let error = |e: JsValue| format!("{e:?}");

    if !rules::allowed_url(url) {
        return Err(REFUSED.to_owned());
    }

    let window = web_sys::window().ok_or("no window")?;
    let controller = web_sys::AbortController::new().map_err(error)?;
    let init = web_sys::RequestInit::new();

    init.set_signal(Some(&controller.signal()));
    rules::fetch_priority(&init, fetch_priority_of(priority));

    let end = start.saturating_add(length.max(1) - 1);

    let headers = match rules::headers(url).map_err(error)? {
        Some(headers) => headers,
        None => web_sys::Headers::new().map_err(error)?,
    };

    headers.set("Range", &format!("bytes={start}-{end}")).map_err(error)?;
    init.set_headers(&headers);

    let response: web_sys::Response = JsFuture::from(window.fetch_with_str_and_init(url, &init))
        .await
        .map_err(error)?
        .dyn_into()
        .map_err(error)?;

    if !response.ok() {
        return Err(format!("HTTP {}", response.status()));
    }
    if response.status() != 206 {
        let size = response.headers().get("content-length").ok().flatten();

        if size.and_then(|s| s.parse::<u64>().ok()).is_none_or(|s| s > length) {
            controller.abort();

            return Err("the server ignores range requests (HTTP 206 expected)".into());
        }
    }

    let buffer = JsFuture::from(response.array_buffer().map_err(error)?)
        .await
        .map_err(error)?;
    let bytes = js_sys::Uint8Array::new(&buffer);

    // The range, or a whole small file's part (`whole_file_part`, as natively)
    if response.status() == 206 {
        return Ok(bytes.to_vec());
    }

    let part = crate::host::whole_file_part(start, length, bytes.length() as usize);

    Ok(bytes.subarray(part.start as u32, part.end as u32).to_vec())
}
