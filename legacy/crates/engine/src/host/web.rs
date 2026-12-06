//! The browser as the engine's host: `performance.now()`, the page's timers and microtasks, its console, `fetch` with
//! the page's rules (`setRequestHeaders`, `setAllowedOrigins`: `isard_system::web::rules`), images decoded by
//! `createImageBitmap` off the main thread, the page's loaders (functions returning promises)

use super::{Aborts, DecodedImage, DrawsCaps, DrawsTiles, Fetch, HEIGHTS_BYTES, Host, TileRequest};
use isard_map::camera::tiles::TileId;
use isard_system::Priority;
use isard_system::web::rules::{self, allowed_url, fetch_priority};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

/// The browser
pub struct Browser;

#[wasm_bindgen]
extern "C" {
    /// A page's raster tiles, or a relief's altitudes (256 × 256 floats); null: no tile there
    #[wasm_bindgen(
        typescript_type = "((z: number, x: number, y: number, signal: AbortSignal) => Promise<ImageBitmap | Float32Array | null>)"
    )]
    #[derive(Clone, PartialEq)]
    pub type PageTiles;

    /// A page's polar caps (`pole` 0 the north, 1 the south: an azimuthal view of it to 85.05°, `size` pixels a side)
    #[wasm_bindgen(
        typescript_type = "((pole: number, size: number, signal: AbortSignal) => Promise<ImageBitmap | null>)"
    )]
    #[derive(Clone)]
    pub type PageCaps;
}

impl Host for Browser {
    type Image = web_sys::ImageBitmap;
    type Abort = web_sys::AbortController;
    type TileLoader = PageTiles;
    type CapLoader = PageCaps;
    type Decoders = Option<JsValue>;

    fn now() -> f64 {
        PERFORMANCE.with(|p| p.as_ref().map_or_else(js_sys::Date::now, web_sys::Performance::now))
    }

    fn sleep(ms: f64) -> impl Future<Output = ()> + 'static {
        let promise = js_sys::Promise::new(&mut |resolve, _| {
            if let Some(window) = web_sys::window() {
                let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms as i32);
            }
        });

        async move {
            let _ = JsFuture::from(promise).await;
        }
    }

    fn spawn(task: impl Future<Output = ()> + 'static) {
        wasm_bindgen_futures::spawn_local(task);
    }

    fn warn(message: &str) {
        web_sys::console::warn_1(&JsValue::from_str(message));
    }

    fn error(message: &str) {
        web_sys::console::error_1(&JsValue::from_str(message));
    }

    async fn fetch_image(
        request: &TileRequest<'_>,
        size: u32,
        blank: &[(u32, u64)],
        edges: Option<&Option<JsValue>>,
    ) -> Result<(Self::Image, Option<Vec<u8>>), Fetch> {
        let response = fetched(request).await?;
        let blob = body(&response).await.map_err(|_| Fetch::Transient)?;

        if super::may_be_blank(blob.size() as usize, blank) {
            let buffer = JsFuture::from(blob.array_buffer())
                .await
                .map_err(|_| Fetch::Transient)?;

            if super::is_blank(&js_sys::Uint8Array::new(&buffer).to_vec(), blank) {
                return Err(Fetch::Missing);
            }
        }

        // Its edges read: decoded by the page's decoding workers, which read them there
        if let Some(workers) = edges.and_then(Option::as_ref)
            && let Some((bitmap, edges)) = decoded_with_edges(workers, &blob, size, request.abort).await?
        {
            return Ok((bitmap, Some(edges)));
        }

        let bitmap = decode(&blob, size).await.map_err(|_| Fetch::Transient)?;

        Ok((bitmap, None))
    }

    async fn fetch_heights(request: &TileRequest<'_>) -> Result<(Vec<f32>, Option<Vec<u8>>), Fetch> {
        let response = fetched(request).await?;
        let buffer = JsFuture::from(response.array_buffer().map_err(|_| Fetch::Transient)?)
            .await
            .map_err(|_| Fetch::Transient)?;
        let buffer: js_sys::ArrayBuffer = buffer.dyn_into().map_err(|_| Fetch::Transient)?;
        let (grid, mask) = (HEIGHTS_BYTES.0 as u32, HEIGHTS_BYTES.1 as u32);
        let length = buffer.byte_length();

        if length != grid && length != grid + mask {
            return Err(Fetch::Transient);
        }

        // One copy, straight into the floats: a Float32Array reads the platform's byte order, little-endian in
        // WebAssembly, that of the grid
        let mut heights = vec![0f32; (grid / 4) as usize];

        js_sys::Float32Array::new_with_byte_offset_and_length(&buffer, 0, grid / 4).copy_to(&mut heights);

        let mask = (length > grid).then(|| js_sys::Uint8Array::new_with_byte_offset(&buffer, grid).to_vec());

        Ok((heights, mask))
    }
}

thread_local! {
    /// The page's high-resolution clock, looked up once
    static PERFORMANCE: Option<web_sys::Performance> = web_sys::window().and_then(|w| w.performance());
}

impl DecodedImage for web_sys::ImageBitmap {
    fn size(&self) -> (u32, u32) {
        (self.width(), self.height())
    }

    fn close(&self) {
        web_sys::ImageBitmap::close(self);
    }
}

impl Aborts for web_sys::AbortController {
    fn start() -> Option<Self> {
        web_sys::AbortController::new().ok()
    }

    fn abort(&self) {
        web_sys::AbortController::abort(self);
    }

    fn aborted(&self) -> bool {
        self.signal().aborted()
    }
}

/// A page's raster tiles: `(z, x, y, signal) => Promise<ImageBitmap | Float32Array | null>`
impl DrawsTiles<web_sys::ImageBitmap, web_sys::AbortController> for PageTiles {
    async fn image(
        &self,
        tile: TileId,
        size: u32,
        abort: &web_sys::AbortController,
    ) -> Result<web_sys::ImageBitmap, Fetch> {
        let value = answer(self.call(tile, abort)).await?;

        sized(value.dyn_into().map_err(|_| Fetch::Transient)?, size).await
    }

    async fn heights(&self, tile: TileId, abort: &web_sys::AbortController) -> Result<Vec<f32>, Fetch> {
        let value = answer(self.call(tile, abort)).await?;
        let grid: js_sys::Float32Array = value.dyn_into().map_err(|_| Fetch::Transient)?;

        if grid.length() as usize != HEIGHTS_BYTES.0 / 4 {
            return Err(Fetch::Transient);
        }

        Ok(grid.to_vec())
    }
}

/// A page's polar caps: `(pole, size, signal) => Promise<ImageBitmap | null>`
impl DrawsCaps<web_sys::ImageBitmap, web_sys::AbortController> for PageCaps {
    async fn cap(&self, pole: u32, size: u32, abort: &web_sys::AbortController) -> Result<web_sys::ImageBitmap, Fetch> {
        let loader: &js_sys::Function = self.unchecked_ref();
        let value = answer(loader.call3(&JsValue::NULL, &pole.into(), &size.into(), abort.signal().as_ref())).await?;

        sized(value.dyn_into().map_err(|_| Fetch::Transient)?, size).await
    }
}

impl PageTiles {
    /// The page's loader called for a tile
    fn call(&self, tile: TileId, abort: &web_sys::AbortController) -> Result<JsValue, JsValue> {
        let loader: &js_sys::Function = self.unchecked_ref();

        loader.call4(
            &JsValue::NULL,
            &tile.z.into(),
            &tile.x.into(),
            &tile.y.into(),
            abort.signal().as_ref(),
        )
    }
}

/// What a page's loader gives (`called`: a promise or a value): missing when null or undefined
async fn answer(called: Result<JsValue, JsValue>) -> Result<JsValue, Fetch> {
    let promise = called.map_err(|_| Fetch::Transient)?;
    let value = JsFuture::from(js_sys::Promise::resolve(&promise))
        .await
        .map_err(|_| Fetch::Transient)?;

    if value.is_null() || value.is_undefined() {
        return Err(Fetch::Missing);
    }

    Ok(value)
}

/// An image of a page's loader at `size` × `size`: another size is resized (uploaded as it is, it would fail and
/// leave the slot's old pixels)
async fn sized(bitmap: web_sys::ImageBitmap, size: u32) -> Result<web_sys::ImageBitmap, Fetch> {
    if bitmap.width() == size && bitmap.height() == size {
        return Ok(bitmap);
    }

    let resized = resize(&bitmap, size).await;

    bitmap.close();

    resized.map_err(|_| Fetch::Transient)
}

/// An image at the pool's size, decoded again off the main thread
async fn resize(bitmap: &web_sys::ImageBitmap, size: u32) -> Result<web_sys::ImageBitmap, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let options = bitmap_options(size);
    let promise = window.create_image_bitmap_with_image_bitmap_and_image_bitmap_options(bitmap, &options)?;

    JsFuture::from(promise).await?.dyn_into()
}

/// Straight alpha (the shader blends it), colors as they are, `size` × `size`
fn bitmap_options(size: u32) -> web_sys::ImageBitmapOptions {
    let options = web_sys::ImageBitmapOptions::new();

    options.set_premultiply_alpha(web_sys::PremultiplyAlpha::None);
    options.set_color_space_conversion(web_sys::ColorSpaceConversion::None);
    options.set_resize_width(size);
    options.set_resize_height(size);

    options
}

/// The response of a tile's request, its status sorted (`super::status`); `responded` set once its server answered
async fn fetched(request: &TileRequest<'_>) -> Result<web_sys::Response, Fetch> {
    // Refused (`setAllowedOrigins`): never asked again
    if !allowed_url(request.url) {
        return Err(Fetch::Missing);
    }

    let response = fetch_response(request).await.map_err(|_| Fetch::Transient)?;

    request.responded.set(true);
    super::status(response.status())?;

    Ok(response)
}

async fn fetch_response(request: &TileRequest<'_>) -> Result<web_sys::Response, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let init = web_sys::RequestInit::new();

    init.set_signal(Some(&request.abort.signal()));
    // The tiles at the screen center first; always explicit (see `fetch_priority`)
    fetch_priority(&init, if request.urgent { Priority::High } else { Priority::Low });
    if let Some(headers) = rules::headers(request.url)? {
        init.set_headers(&headers);
    }
    // The Géoplateforme sends its error answers with a 21-day cache lifetime: a retry served from the cache would
    // read the same error for weeks; reloading also replaces the cached error
    if request.reload {
        init.set_cache(web_sys::RequestCache::Reload);
    }

    JsFuture::from(window.fetch_with_str_and_init(request.url, &init))
        .await?
        .dyn_into()
}

/// The body of a response
async fn body(response: &web_sys::Response) -> Result<web_sys::Blob, JsValue> {
    JsFuture::from(response.blob()?).await?.dyn_into()
}

/// An image decoded by the page's decoding workers at `size` × `size`, with its four edges' pixels
/// (`raster::blank::edges`): their `decodeImage(blob, size, signal)`, resolving with `{ bitmap, edges }`. None when the
/// pool has no such method or no worker left (it resolves with null): decoded in the page then, its edges unread. A
/// rejection (a decoding error, the request aborted) is a transient failure, as a decoding error in the page
async fn decoded_with_edges(
    workers: &JsValue,
    blob: &web_sys::Blob,
    size: u32,
    abort: &web_sys::AbortController,
) -> Result<Option<(web_sys::ImageBitmap, Vec<u8>)>, Fetch> {
    let Some(decode) = js_sys::Reflect::get(workers, &JsValue::from_str("decodeImage"))
        .ok()
        .and_then(|method| method.dyn_into::<js_sys::Function>().ok())
    else {
        return Ok(None);
    };
    let promise = decode
        .call3(workers, blob, &size.into(), abort.signal().as_ref())
        .map_err(|_| Fetch::Transient)?;
    let decoded = JsFuture::from(js_sys::Promise::resolve(&promise))
        .await
        .map_err(|_| Fetch::Transient)?;

    if decoded.is_null() || decoded.is_undefined() {
        return Ok(None);
    }

    let field = |name: &str| js_sys::Reflect::get(&decoded, &JsValue::from_str(name)).map_err(|_| Fetch::Transient);
    let bitmap: web_sys::ImageBitmap = field("bitmap")?.dyn_into().map_err(|_| Fetch::Transient)?;
    let Ok(edges) = field("edges")?.dyn_into::<js_sys::Uint8Array>() else {
        bitmap.close();
        return Err(Fetch::Transient);
    };

    Ok(Some((bitmap, edges.to_vec())))
}

async fn decode(blob: &web_sys::Blob, size: u32) -> Result<web_sys::ImageBitmap, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    // Every slot has the pool's size: any other size (512 px tiles, an error image) is resized, never half-copied
    let options = bitmap_options(size);
    let bitmap = JsFuture::from(window.create_image_bitmap_with_blob_and_image_bitmap_options(blob, &options)?).await?;

    bitmap.dyn_into()
}

/// The error of a request refused (`setAllowedOrigins`): final, never asked again
pub const REFUSED: &str = "isard: outside the allowed origins";

/// Whether a failure is a refusal: the engine's (`REFUSED`), or a worker's (the page's `refusedError`, as its text)
#[must_use]
pub fn is_refused(error: &str) -> bool {
    error.contains("outside the allowed origins")
}

/// A Fetch Priority by the name the page's loaders and the 3D Tiles' loading give it (`"high"`, `"low"`)
#[must_use]
pub fn priority(name: &str) -> Priority {
    match name {
        "high" => Priority::High,
        "low" => Priority::Low,
        _ => Priority::Auto,
    }
}
