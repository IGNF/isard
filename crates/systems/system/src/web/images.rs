//! `ImageDecode` in the browser: the response's `Blob` handed to `createImageBitmap` (off the main thread, the browser's
//! own decoder), straight alpha, its colors as they are, at the size asked for. A raster tile's edges are read by the
//! page's decoding workers when they are given (their `decodeImage(blob, size, signal)`), never on the main thread.
//! Pixels read as data (`decode_pixels`, a relief's altitudes) are read by those workers too (`decodePixels`), in the
//! page only without them.

use crate::ports::image_decode::{DecodeError, DecodeSize, Decoded, ImageDecode};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen]
extern "C" {
    /// The global `createImageBitmap`: the page's, or the worker's
    #[wasm_bindgen(catch, js_name = createImageBitmap)]
    fn create_image_bitmap(
        image: &web_sys::Blob,
        options: &web_sys::ImageBitmapOptions,
    ) -> Result<js_sys::Promise, JsValue>;
}

/// The browser's decoder, and the page's decoding workers that read an image's edges
pub struct Images<'a> {
    /// The page's decoding workers (`decodeImage(blob, size, signal)` resolving with `{ bitmap, edges }`, or null
    /// without a worker left); none: the edges are not read
    workers: Option<&'a JsValue>,
    /// Aborts the workers' decoding (the tile no longer wanted)
    signal: Option<web_sys::AbortSignal>,
}

impl<'a> Images<'a> {
    /// The browser's decoder; `workers`: the page's decoding workers, which read the edges asked for, their decoding
    /// aborted by `signal`
    #[must_use]
    pub const fn new(workers: Option<&'a JsValue>, signal: Option<web_sys::AbortSignal>) -> Self {
        Self { workers, signal }
    }
}

impl ImageDecode for Images<'_> {
    type Encoded = web_sys::Blob;
    type Image = web_sys::ImageBitmap;

    async fn decode(
        &self,
        blob: web_sys::Blob,
        size: DecodeSize,
    ) -> Result<Decoded<web_sys::ImageBitmap>, DecodeError> {
        // Its edges read: decoded by the page's decoding workers, which read them there
        if let (DecodeSize::SquareWithEdges(side), Some(workers)) = (size, self.workers)
            && let Some(decoded) = decoded_with_edges(workers, &blob, side, self.signal.as_ref()).await?
        {
            return Ok(decoded);
        }

        let image = JsFuture::from(decoding(&blob, size)?)
            .await
            .map_err(|e| unreadable(&e))?;

        Ok(Decoded {
            image: image.unchecked_into(),
            edges: None,
        })
    }

    async fn decode_pixels(&self, blob: web_sys::Blob, side: u32) -> Result<Vec<u8>, DecodeError> {
        if let Some(workers) = self.workers
            && let Some(pixels) = pixels_by_workers(workers, &blob, side, self.signal.as_ref()).await?
        {
            return Ok(pixels);
        }

        let Decoded { image, .. } = self.decode(blob, DecodeSize::Pixels(side)).await?;
        let pixels = pixels(&image, side, side);

        image.close();
        pixels
    }
}

/// An encoded image's bytes (a model's PNG or JPEG texture) as a `Blob` of media type `mime`, to decode (`decoding`)
///
/// # Errors
///
/// The browser refuses to make the `Blob`
pub fn encoded(bytes: &[u8], mime: &str) -> Result<web_sys::Blob, DecodeError> {
    let options = web_sys::BlobPropertyBag::new();

    options.set_type(mime);

    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));

    web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).map_err(|e| unreadable(&e))
}

/// The browser's decoding of `blob` at `size` started (`createImageBitmap`, the options `ImageDecode::decode` gives
/// it): its promise, resolving with the `ImageBitmap`. Several started at once decode side by side, awaited together
/// (`Promise.all`, a 3D tile's images) without a future each
///
/// # Errors
///
/// The browser refuses the image at once (no `createImageBitmap` here)
pub fn decoding(blob: &web_sys::Blob, size: DecodeSize) -> Result<js_sys::Promise, DecodeError> {
    let options = bitmap_options(size.dimensions());

    // Colors read as data: the nearest pixel, never a blend of two
    if let DecodeSize::Pixels(_) = size {
        options.set_resize_quality(web_sys::ResizeQuality::Pixelated);
    }

    create_image_bitmap(blob, &options).map_err(|e| unreadable(&e))
}

/// The pixels (RGBA8, rows from the top) of an image of `width` × `height`, read back from a canvas of the page or the
/// worker, made for reading (`willReadFrequently`: kept in memory, no read back from the GPU): a relief's altitudes, a
/// 3D tile's opaque image to compress
///
/// # Errors
///
/// No 2D canvas here, or the image cannot be drawn
pub fn pixels(image: &web_sys::ImageBitmap, width: u32, height: u32) -> Result<Vec<u8>, DecodeError> {
    let failed = |e: JsValue| unreadable(&e);
    let canvas = web_sys::OffscreenCanvas::new(width, height).map_err(failed)?;
    let options = js_sys::Object::new();

    js_sys::Reflect::set(&options, &JsValue::from_str("willReadFrequently"), &JsValue::TRUE).map_err(failed)?;

    let context: web_sys::OffscreenCanvasRenderingContext2d = canvas
        .get_context_with_context_options("2d", &options)
        .map_err(failed)?
        .ok_or_else(|| DecodeError::Unreadable("no 2D context".into()))?
        .unchecked_into();

    context.draw_image_with_image_bitmap(image, 0.0, 0.0).map_err(failed)?;

    let data = context
        .get_image_data(0.0, 0.0, f64::from(width), f64::from(height))
        .map_err(failed)?;

    Ok(data.data().0)
}

/// The pixels of an image decoded by the page's decoding workers at `side` × `side`; None when they have no such
/// method or no worker left (they resolve with null). A rejection is a decoding error, or the decoding aborted
async fn pixels_by_workers(
    workers: &JsValue,
    blob: &web_sys::Blob,
    side: u32,
    signal: Option<&web_sys::AbortSignal>,
) -> Result<Option<Vec<u8>>, DecodeError> {
    let Some(decode) = js_sys::Reflect::get(workers, &JsValue::from_str("decodePixels"))
        .ok()
        .and_then(|method| method.dyn_into::<js_sys::Function>().ok())
    else {
        return Ok(None);
    };
    let failed = |error: JsValue| match signal {
        Some(signal) if signal.aborted() => DecodeError::Aborted,
        _ => unreadable(&error),
    };
    let signal = signal.map_or(JsValue::UNDEFINED, Into::into);
    let promise = decode.call3(workers, blob, &side.into(), &signal).map_err(failed)?;
    let pixels = JsFuture::from(js_sys::Promise::resolve(&promise))
        .await
        .map_err(failed)?;

    if pixels.is_null() || pixels.is_undefined() {
        return Ok(None);
    }

    let pixels: js_sys::Uint8Array = pixels
        .dyn_into()
        .map_err(|_| DecodeError::Unreadable("the workers gave no pixels".into()))?;

    Ok(Some(pixels.to_vec()))
}

/// The options of `createImageBitmap` for an image the shaders read: straight alpha (they blend it), colors as they
/// are, `side` × `side` (any other size resized, never half-copied into a texture's slot) or the image's own size
/// without. Also the engine's page images (`bindings/engine/src/cartography/page.rs`), resized to a raster's pool
#[must_use]
pub fn bitmap_options(dimensions: Option<(u32, u32)>) -> web_sys::ImageBitmapOptions {
    let options = web_sys::ImageBitmapOptions::new();

    options.set_premultiply_alpha(web_sys::PremultiplyAlpha::None);
    options.set_color_space_conversion(web_sys::ColorSpaceConversion::None);

    if let Some((width, height)) = dimensions {
        options.set_resize_width(width);
        options.set_resize_height(height);
    }

    options
}

/// An image decoded by the page's decoding workers at `size` × `size`, with its four edges' pixels
/// (`ports::image_decode::edges`). None when the workers have no such method or no worker left (they resolve with
/// null): decoded here then, its edges unread. A rejection is a decoding error, or the decoding aborted
async fn decoded_with_edges(
    workers: &JsValue,
    blob: &web_sys::Blob,
    size: u32,
    signal: Option<&web_sys::AbortSignal>,
) -> Result<Option<Decoded<web_sys::ImageBitmap>>, DecodeError> {
    let Some(decode) = js_sys::Reflect::get(workers, &JsValue::from_str("decodeImage"))
        .ok()
        .and_then(|method| method.dyn_into::<js_sys::Function>().ok())
    else {
        return Ok(None);
    };
    let failed = |error: JsValue| match signal {
        Some(signal) if signal.aborted() => DecodeError::Aborted,
        _ => unreadable(&error),
    };
    let signal = signal.map_or(JsValue::UNDEFINED, Into::into);
    let promise = decode.call3(workers, blob, &size.into(), &signal).map_err(failed)?;
    let decoded = JsFuture::from(js_sys::Promise::resolve(&promise))
        .await
        .map_err(failed)?;

    if decoded.is_null() || decoded.is_undefined() {
        return Ok(None);
    }

    let field = |name: &str| js_sys::Reflect::get(&decoded, &JsValue::from_str(name)).map_err(|e| unreadable(&e));
    let image: web_sys::ImageBitmap = field("bitmap")?
        .dyn_into()
        .map_err(|_| DecodeError::Unreadable("the workers gave no image".into()))?;
    let Ok(edges) = field("edges")?.dyn_into::<js_sys::Uint8Array>() else {
        image.close();
        return Err(DecodeError::Unreadable("the workers gave no edges".into()));
    };

    Ok(Some(Decoded {
        image,
        edges: Some(edges.to_vec()),
    }))
}

/// The error of an image the browser could not decode, with its message (a rejection of `decoding`'s promise)
#[must_use]
pub fn unreadable(error: &JsValue) -> DecodeError {
    DecodeError::Unreadable(super::message(error))
}
