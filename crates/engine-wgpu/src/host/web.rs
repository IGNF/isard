//! The browser as the engine's host: `performance.now()`, the page's timers and microtasks, its console, `fetch` with
//! the page's rules (`setRequestHeaders`, `setAllowedOrigins`), images decoded by `createImageBitmap` off the main
//! thread, the page's loaders (functions returning promises)

use super::{Aborts, DecodedImage, DrawsCaps, DrawsTiles, Fetch, HEIGHTS_BYTES, Host, TileRequest};
use isard_core::view::tiles::TileId;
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

    async fn fetch_image(request: &TileRequest<'_>, size: u32, blank: &[(u32, u64)]) -> Result<Self::Image, Fetch> {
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

        decode(&blob, size).await.map_err(|_| Fetch::Transient)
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

    fn copy_into(&self, queue: &wgpu::Queue, destination: wgpu::TexelCopyTextureInfo, size: wgpu::Extent3d) {
        queue.copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo {
                source: wgpu::ExternalImageSource::ImageBitmap(self.clone()),
                origin: wgpu::Origin2d::ZERO,
                flip_y: false,
            },
            wgpu::CopyExternalImageDestInfo {
                texture: destination.texture,
                mip_level: destination.mip_level,
                origin: destination.origin,
                aspect: destination.aspect,
                color_space: wgpu::PredefinedColorSpace::Srgb,
                // Straight alpha, as decoded: the shaders blend it
                premultiplied_alpha: false,
            },
            size,
        );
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
    fetch_priority(&init, if request.urgent { "high" } else { "low" });
    request_headers(&init, request.url, &[])?;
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

async fn decode(blob: &web_sys::Blob, size: u32) -> Result<web_sys::ImageBitmap, JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    // Every slot has the pool's size: any other size (512 px tiles, an error image) is resized, never half-copied
    let options = bitmap_options(size);
    let bitmap = JsFuture::from(window.create_image_bitmap_with_blob_and_image_bitmap_options(blob, &options)?).await?;

    bitmap.dyn_into()
}

/// Headers added to the requests whose URL starts with a prefix: the prefix and its name and value pairs
pub type HeaderRule = (String, Vec<(String, String)>);

thread_local! {
    /// Headers added to the requests by URL prefix (`setRequestHeaders`), the shortest prefix first
    static REQUEST_HEADERS: std::cell::RefCell<Vec<HeaderRule>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Replaces the headers added to the requests by URL prefix
pub fn set_request_headers(rules: Vec<HeaderRule>) {
    REQUEST_HEADERS.with(|r| *r.borrow_mut() = rules);
}

thread_local! {
    /// The page's check of a request's URL (`setAllowedOrigins`: whether it may go there, reported when not); none
    /// while any may
    static URL_CHECK: std::cell::RefCell<Option<js_sys::Function>> = const { std::cell::RefCell::new(None) };
}

/// Replaces the page's check of a request's URL
pub fn set_url_check(check: Option<js_sys::Function>) {
    URL_CHECK.with(|c| *c.borrow_mut() = check);
}

/// The error of a request refused (`setAllowedOrigins`): final, never asked again
pub const REFUSED: &str = "isard: outside the allowed origins";

/// Whether a failure is a refusal: the engine's (`REFUSED`), or a worker's (the page's `refusedError`, as its text)
#[must_use]
pub fn is_refused(error: &str) -> bool {
    error.contains("outside the allowed origins")
}

/// Whether a request may go to `url` (`setAllowedOrigins`), the page reporting it when not. The check is called
/// outside the borrow (the page's report may set the rules again), and a check that throws refuses
#[must_use]
pub fn allowed_url(url: &str) -> bool {
    let check = URL_CHECK.with(|c| c.borrow().clone());

    check.is_none_or(|check| {
        check
            .call1(&JsValue::NULL, &JsValue::from_str(url))
            .is_ok_and(|allowed| allowed.as_bool() != Some(false))
    })
}

/// Sets on `init` the headers of the rules matching `url`, with `extra` (a range); nothing when none applies. The URL
/// checked before (`allowed_url`)
///
/// # Errors
///
/// The browser refused a header
pub fn request_headers(init: &web_sys::RequestInit, url: &str, extra: &[(&str, &str)]) -> Result<(), JsValue> {
    let matching: Vec<(String, String)> = REQUEST_HEADERS.with(|r| {
        r.borrow()
            .iter()
            .filter(|(prefix, _)| url.starts_with(prefix.as_str()))
            .flat_map(|(_, headers)| headers.iter().cloned())
            .collect()
    });

    if matching.is_empty() && extra.is_empty() {
        return Ok(());
    }

    let headers = web_sys::Headers::new()?;

    for (name, value) in matching
        .iter()
        .map(|(n, v)| (n.as_str(), v.as_str()))
        .chain(extra.iter().copied())
    {
        headers.set(name, value)?;
    }
    init.set_headers(&headers);

    Ok(())
}

/// Sets the Fetch Priority of a request (`"high"`, `"low"`, `"auto"`). Besides ordering, an explicit priority keeps
/// Firefox from holding the request back: by default it throttles plain fetches for as long as another request of the
/// page is pending, ~10 s per slow server response (`network.http.throttle.enable`)
pub fn fetch_priority(init: &web_sys::RequestInit, priority: &str) {
    // Setting a property on a plain options object cannot fail; browsers without Fetch Priority ignore it
    let _ = js_sys::Reflect::set(init, &JsValue::from_str("priority"), &JsValue::from_str(priority));
}
