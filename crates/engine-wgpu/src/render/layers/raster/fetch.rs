//! The downloads of a raster source: images decoded by the browser, altitudes as raw floats, tiles and altitudes drawn
//! by the page's loader; and the timer of the retries

use isard_core::raster::TILE;
use isard_core::raster::data::{apply_mask, mark_no_data, to_ellipsoid};
use isard_core::view::tiles::TileId;
use std::cell::Cell;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// The content of an arrived tile
pub enum Pixels {
    /// A decoded image, not premultiplied
    Image(web_sys::ImageBitmap),
    /// 256 × 256 altitudes, rows from the north
    Heights(Vec<f32>),
    /// Nothing: a tile the layer's mask leaves out, never fetched
    Empty,
}

impl Pixels {
    /// Frees the decoded image, outside the wasm heap
    pub fn close(&self) {
        if let Self::Image(bitmap) = self {
            bitmap.close();
        }
    }
}

/// Why a tile could not be had
pub enum Fetch {
    /// No tile at this place (404, 204): final
    Missing,
    /// Network error, server error, decoding error: worth a retry
    Transient,
    /// The server asks for fewer requests (429, 503): retried later, the source slowing down
    Throttled,
}

/// Fetches an image and decodes it off the main thread, without premultiplied alpha (the shader blends straight
/// alpha). `priority`: the Fetch Priority (`"high"`, `"low"`).
/// `reload`: bypass the HTTP cache. The Géoplateforme sends its error answers with a 21-day cache lifetime: a retry
/// served from the cache would read the same error for weeks; reloading also replaces the cached error. An answer
/// of one of the source's `blank` tiles (byte length, FNV-1a 64) is no tile: its length checked first, free, its
/// bytes hashed only when it matches (a few kilobytes, a uniform image)
pub async fn fetch_bitmap(
    url: &str,
    (size, blank): (i32, &[(u32, u64)]),
    request: (&web_sys::AbortSignal, &Cell<bool>),
    reload: bool,
    priority: &str,
) -> Result<web_sys::ImageBitmap, Fetch> {
    let response = fetched(url, request, reload, priority).await?;
    let blob = body(&response).await.map_err(|_| Fetch::Transient)?;

    if is_blank(&blob, blank).await.map_err(|_| Fetch::Transient)? {
        return Err(Fetch::Missing);
    }

    decode(&blob, size).await.map_err(|_| Fetch::Transient)
}

/// Whether a tile's body is one of the source's blank tiles
async fn is_blank(blob: &web_sys::Blob, blank: &[(u32, u64)]) -> Result<bool, JsValue> {
    let length = blob.size() as u32;

    if !blank.iter().any(|&(bytes, _)| bytes == length) {
        return Ok(false);
    }

    let buffer = JsFuture::from(blob.array_buffer()).await?;
    let hash = fnv1a(&js_sys::Uint8Array::new(&buffer).to_vec());

    Ok(blank.contains(&(length, hash)))
}

/// FNV-1a, 64 bits
#[must_use]
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// A tile drawn by the page's loader: an image of the pool's size (`size`; another size is resized: uploaded as it
/// is, it would fail and leave the slot's old pixels), `null` for no tile here
pub async fn draw_tile(
    loader: &js_sys::Function,
    tile: TileId,
    size: i32,
    signal: &web_sys::AbortSignal,
) -> Result<web_sys::ImageBitmap, Fetch> {
    let value = call_loader(loader, tile, signal).await?;
    let bitmap: web_sys::ImageBitmap = value.dyn_into().map_err(|_| Fetch::Transient)?;

    if bitmap.width() == size as u32 && bitmap.height() == size as u32 {
        return Ok(bitmap);
    }

    let resized = resize(&bitmap, size).await;

    bitmap.close();

    resized.map_err(|_| Fetch::Transient)
}

/// A polar cap drawn by the page's loader (`(pole, size, signal) => Promise<ImageBitmap | null>`, `pole` 0 the north,
/// 1 the south): an image of `size` pixels a side (another size resized), `null` for nothing there
pub async fn draw_cap(
    loader: &js_sys::Function,
    pole: u32,
    size: i32,
    signal: &web_sys::AbortSignal,
) -> Result<web_sys::ImageBitmap, Fetch> {
    let promise = loader
        .call3(&JsValue::NULL, &pole.into(), &size.into(), signal.as_ref())
        .map_err(|_| Fetch::Transient)?;
    let value = JsFuture::from(js_sys::Promise::resolve(&promise))
        .await
        .map_err(|_| Fetch::Transient)?;

    if value.is_null() || value.is_undefined() {
        return Err(Fetch::Missing);
    }

    let bitmap: web_sys::ImageBitmap = value.dyn_into().map_err(|_| Fetch::Transient)?;

    if bitmap.width() == size as u32 && bitmap.height() == size as u32 {
        return Ok(bitmap);
    }

    let resized = resize(&bitmap, size).await;

    bitmap.close();

    resized.map_err(|_| Fetch::Transient)
}

/// An image at the pool's size, decoded again off the main thread
async fn resize(bitmap: &web_sys::ImageBitmap, size: i32) -> Result<web_sys::ImageBitmap, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let options = bitmap_options(size);
    let promise = window.create_image_bitmap_with_image_bitmap_and_image_bitmap_options(bitmap, &options)?;

    JsFuture::from(promise).await?.dyn_into()
}

/// Straight alpha (the shader blends it), colors as they are, `size` × `size`
fn bitmap_options(size: i32) -> web_sys::ImageBitmapOptions {
    let options = web_sys::ImageBitmapOptions::new();

    options.set_premultiply_alpha(web_sys::PremultiplyAlpha::None);
    options.set_color_space_conversion(web_sys::ColorSpaceConversion::None);
    options.set_resize_width(size as u32);
    options.set_resize_height(size as u32);

    options
}

/// Altitudes of a tile drawn by the page's loader (decoded from an encoding the engine does not read, such as the
/// RGB of Terrarium PNGs): 256 × 256 floats, rows from the north, `null` for no tile here. No-data and the geoid as for
/// a fetched grid
pub async fn draw_heights(
    loader: &js_sys::Function,
    tile: TileId,
    geoid: bool,
    no_data: f32,
    signal: &web_sys::AbortSignal,
) -> Result<Vec<f32>, Fetch> {
    let value = call_loader(loader, tile, signal).await?;
    let grid: js_sys::Float32Array = value.dyn_into().map_err(|_| Fetch::Transient)?;

    if grid.length() != (TILE * TILE) as u32 {
        return Err(Fetch::Transient);
    }

    let mut heights = grid.to_vec();

    mark_no_data(&mut heights, no_data);
    if geoid {
        to_ellipsoid(tile, &mut heights);
    }

    Ok(heights)
}

/// Altitudes of a tile: a full grid of 256 × 256 little-endian f32, maybe followed by the validity mask of an `ArcGIS`
/// image service (1 bit per pixel). A server error may come as a 200 with an XML exception: only a grid counts.
/// No-data (outside the coverage, under `no_data`) is marked, filled at the upload (`data::fill_no_data`)
pub async fn fetch_heights(
    url: &str,
    (tile, geoid, no_data): (TileId, bool, f32),
    request: (&web_sys::AbortSignal, &Cell<bool>),
    reload: bool,
    priority: &str,
) -> Result<Vec<f32>, Fetch> {
    let response = fetched(url, request, reload, priority).await?;
    let buffer = JsFuture::from(response.array_buffer().map_err(|_| Fetch::Transient)?)
        .await
        .map_err(|_| Fetch::Transient)?;
    let buffer: js_sys::ArrayBuffer = buffer.dyn_into().map_err(|_| Fetch::Transient)?;
    let (grid, mask) = ((TILE * TILE * 4) as u32, (TILE * TILE / 8) as u32);
    let length = buffer.byte_length();

    if length != grid && length != grid + mask {
        return Err(Fetch::Transient);
    }

    // One copy, straight into the floats: a Float32Array reads the platform's byte order, little-endian in
    // WebAssembly, that of the grid
    let mut heights = vec![0f32; (TILE * TILE) as usize];

    js_sys::Float32Array::new_with_byte_offset_and_length(&buffer, 0, grid / 4).copy_to(&mut heights);
    if length > grid {
        apply_mask(
            &mut heights,
            &js_sys::Uint8Array::new_with_byte_offset(&buffer, grid).to_vec(),
        );
    }
    mark_no_data(&mut heights, no_data);
    if geoid {
        to_ellipsoid(tile, &mut heights);
    }

    Ok(heights)
}

/// The response of a tile's request: missing (204, 404, 410: no tile there), throttled (429, 503) or failed (another
/// status, the network) apart; `responded` set once its server answered (its body may still be on the way)
async fn fetched(
    url: &str,
    (signal, responded): (&web_sys::AbortSignal, &Cell<bool>),
    reload: bool,
    priority: &str,
) -> Result<web_sys::Response, Fetch> {
    // Refused (`setAllowedOrigins`): never asked again
    if !crate::js::allowed_url(url) {
        return Err(Fetch::Missing);
    }

    let response = fetch_response(url, signal, reload, priority)
        .await
        .map_err(|_| Fetch::Transient)?;

    responded.set(true);

    match response.status() {
        204 | 404 | 410 => Err(Fetch::Missing),
        429 | 503 => Err(Fetch::Throttled),
        200..=299 => Ok(response),
        _ => Err(Fetch::Transient),
    }
}

/// What the page's loader gives for a tile (`loader(z, x, y, signal)`, a promise or a value): missing when null or
/// undefined
async fn call_loader(loader: &js_sys::Function, tile: TileId, signal: &web_sys::AbortSignal) -> Result<JsValue, Fetch> {
    let promise = loader
        .call4(
            &JsValue::NULL,
            &tile.z.into(),
            &tile.x.into(),
            &tile.y.into(),
            signal.as_ref(),
        )
        .map_err(|_| Fetch::Transient)?;
    let value = JsFuture::from(js_sys::Promise::resolve(&promise))
        .await
        .map_err(|_| Fetch::Transient)?;

    if value.is_null() || value.is_undefined() {
        return Err(Fetch::Missing);
    }

    Ok(value)
}

async fn fetch_response(
    url: &str,
    signal: &web_sys::AbortSignal,
    reload: bool,
    priority: &str,
) -> Result<web_sys::Response, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let init = web_sys::RequestInit::new();

    init.set_signal(Some(signal));
    // The tiles at the screen center first; always explicit (see `fetch_priority`)
    crate::js::fetch_priority(&init, priority);
    crate::js::request_headers(&init, url, &[])?;
    if reload {
        init.set_cache(web_sys::RequestCache::Reload);
    }

    JsFuture::from(window.fetch_with_str_and_init(url, &init))
        .await?
        .dyn_into()
}

/// The body of a response
async fn body(response: &web_sys::Response) -> Result<web_sys::Blob, JsValue> {
    JsFuture::from(response.blob()?).await?.dyn_into()
}

async fn decode(blob: &web_sys::Blob, size: i32) -> Result<web_sys::ImageBitmap, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    // Every slot has the pool's size: any other size (512 px tiles, an error image) is resized, never half-copied
    let options = bitmap_options(size);
    let bitmap = JsFuture::from(window.create_image_bitmap_with_blob_and_image_bitmap_options(blob, &options)?).await?;

    bitmap.dyn_into()
}
