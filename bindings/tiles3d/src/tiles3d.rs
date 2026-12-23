//! The 3D Tiles module (`isard_tiles3d_bg.wasm`): what the decoding workers run of a 3D tile's content task
//! (`isard-layers::city::tiles3d::task`), and of a model layer's glTF binary, each in one call: the file downloaded
//! through the `Fetch` port of `isard-system::web`, decoded, its images prepared for the GPU (decoded by the browser's
//! `createImageBitmap`, the `ImageDecode` port; an opaque one compressed in BC1 or ETC1 where the task asks for it; a
//! KTX2 one transcoded), the words the engine reads back and the images beside them.
//!
//! Draco geometry and KTX2 images are decoded here only in the modules built with them, loaded with the first file
//! that has some, as the SOG module reads SOG files: the Draco module (`bindings/draco`, feature `draco`), the KTX2
//! module (`bindings/ktx2`, features `ktx2` and `draco`). A file this module cannot decode is handed back with the
//! name of the module that can (`TaskHandOver`), for the worker to run the same task there on the same bytes. Only the
//! JavaScript boundary is here.

#[cfg(feature = "draco")]
use isard_graphic_engine::formats::draco;
#[cfg(feature = "ktx2")]
use isard_graphic_engine::formats::ktx2;
use isard_graphic_engine::formats::texture;
use isard_layers::city::models::file::{self, ModelFormat};
use isard_layers::city::tiles3d::task::{self, Loaded, Tiles3dTask};
use isard_system::web::images::{self, Images};
use isard_system::web::{Browser, rules};
use isard_system::{DecodeSize, Decoded, Fetch, FetchError, ImageDecode, Priority, Request};
use js_sys::{Array, BigUint64Array, Object, Promise, Reflect, Uint8Array};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, future_to_promise};

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** The compressed texture formats the page's GPU reads */
export interface TextureFormats {
  astc: boolean;
  bptc: boolean;
  etc: boolean;
  s3tc: boolean;
}

/**
 * A texture compressed for the GPU, a KTX2 image transcoded or an opaque image compressed in BC1 or ETC1: a WebGL
 * internal format and its mip levels, from the largest
 */
export interface CompressedTexture {
  /** WebGL internal format (compressed, or RGBA8 for a KTX2 image when the GPU reads none of the targets) */
  format: number;
  levels: { width: number; height: number; data: Uint8Array<ArrayBuffer> }[];
}

/** What a task gave: its words for the engine (`Loaded::to_words`, a model's `Mesh::to_words`), its images emptied
 * there and given apart prepared for the GPU, one per index of the mesh's images, and what the reply transfers (the
 * words' buffer, each bitmap, each texture level's bytes) */
export interface TaskOutput {
  words: BigUint64Array<ArrayBuffer>;
  images: (ImageBitmap | CompressedTexture)[];
  transfer: Transferable[];
}

/** A file this module does not decode (Draco geometry, KTX2 images, a SOG file), downloaded: run the same task in
 * module `module` with it */
export interface TaskHandOver {
  module: 'draco' | 'ktx2' | 'sog';
  content: Uint8Array<ArrayBuffer>;
}
"#;

/// A 3D tile's task (`input`: `Tiles3dTask::to_bytes`) run: its content downloaded (or `content`, handed over by
/// another module), the tile's children or the tile decoded, its images prepared for the GPU in `formats`
/// (`TextureFormats`, the opaque ones compressed where `Tiles3dTask::compress`); nothing at its URL or a URL the
/// page's rules refuse said in the words. A content with what this module does not decode is handed back
/// (`TaskHandOver`)
///
/// # Errors
///
/// `input` is not a task's, the download failed (`isard: <url>: HTTP <status>`, no answer, aborted), or the content or
/// one of its images does not decode
#[wasm_bindgen(js_name = runTiles3dTask, unchecked_return_type = "TaskOutput | TaskHandOver")]
pub async fn run_tiles3d_task(
    input: Vec<u8>,
    signal: web_sys::AbortSignal,
    #[wasm_bindgen(unchecked_param_type = "TextureFormats")] formats: JsValue,
    content: Option<Uint8Array>,
) -> Result<JsValue, JsValue> {
    let task = Tiles3dTask::from_bytes(&input).map_err(|e| JsError::new(&e))?;
    let content = match content {
        Some(content) => content,
        None => match task::download(&Browser::new(Some(signal)), &task).await {
            Ok(Some(body)) => body,
            Ok(None) => return output(&Loaded::Missing.to_words(), Vec::new(), &formats, false).await,
            Err(FetchError::Refused) => return output(&Loaded::Refused.to_words(), Vec::new(), &formats, false).await,
            Err(error) => return Err(JsError::new(&format!("isard: {}: {error}", task.url)).into()),
        },
    };
    let bytes = content.to_vec();

    if let Some(module) = decoders_missing(&bytes).map_err(|e| JsError::new(&e))? {
        return hand_over(module, &content);
    }

    let mut loaded = task::run(&task, &bytes, &draco_geometries(&bytes)?).map_err(|e| JsError::new(&e))?;
    let images = match &mut loaded {
        Loaded::Tile(mesh) => take_images(&mut mesh.images),
        Loaded::Children(_) | Loaded::Missing | Loaded::Refused => Vec::new(),
    };

    output(&loaded.to_words(), images, &formats, task.compress).await
}

/// A model layer's glTF binary (`input`: `ModelFormat::task_input`) run: downloaded at a high priority (or `content`,
/// handed over by another module), decoded at rest, y-up turned to z-up (as natively, `city::models::file::decode`),
/// its images prepared for the GPU (never compressed). A file with what this module does not decode is handed back
/// (`TaskHandOver`)
///
/// # Errors
///
/// `input` is not a glTF binary's, the download failed or found nothing, or the file or one of its images does not
/// decode
#[wasm_bindgen(js_name = runModelTask, unchecked_return_type = "TaskOutput | TaskHandOver")]
pub async fn run_model_task(
    input: Vec<u8>,
    signal: web_sys::AbortSignal,
    #[wasm_bindgen(unchecked_param_type = "TextureFormats")] formats: JsValue,
    content: Option<Uint8Array>,
) -> Result<JsValue, JsValue> {
    let (ModelFormat::Glb, url) = ModelFormat::read_task_input(&input).map_err(|e| JsError::new(&e))? else {
        return Err(JsError::new("runModelTask: a glTF binary only").into());
    };
    let content = if let Some(content) = content {
        content
    } else {
        download_model(url, signal).await?
    };
    let bytes = content.to_vec();

    if let Some(module) = decoders_missing(&bytes).map_err(|e| JsError::new(&e))? {
        return hand_over(module, &content);
    }

    let mut mesh = file::decode(&bytes).map_err(|e| JsError::new(&format!("{url}: {e}")))?;
    let images = take_images(&mut mesh.images);

    output(&mesh.to_words(), images, &formats, false).await
}

/// A model's file downloaded at a high priority, through the page's request rules
async fn download_model(url: &str, signal: web_sys::AbortSignal) -> Result<Uint8Array, JsValue> {
    let request = Request {
        priority: Priority::High,
        ..Request::new(url)
    };

    Browser::new(Some(signal))
        .fetch(&request)
        .await
        .map_err(|e| JsError::new(&format!("isard: {url}: {e}")))?
        .ok_or_else(|| JsError::new(&format!("isard: {url}: not found")).into())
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

/// The module that decodes what this one leaves out of a file, None where this one decodes all of it: a SOG file, KTX2
/// images (`KHR_texture_basisu`, listed in its glTF's `extensionsUsed`: the name searched in the bytes, never a
/// second reading of its JSON), Draco geometry
fn decoders_missing(bytes: &[u8]) -> Result<Option<&'static str>, String> {
    if !cfg!(feature = "sog") && task::is_zip(bytes) {
        return Ok(Some("sog"));
    }
    if !cfg!(feature = "ktx2") && uses_ktx2(bytes) {
        return Ok(Some("ktx2"));
    }
    if !cfg!(feature = "draco") && !task::draco_requests(bytes)?.is_empty() {
        return Ok(Some("draco"));
    }

    Ok(None)
}

/// Whether a content or a glTF binary names `KHR_texture_basisu` (a JSON document never has images)
fn uses_ktx2(bytes: &[u8]) -> bool {
    const NAME: &[u8] = b"KHR_texture_basisu";

    !task::is_json(bytes) && bytes.windows(NAME.len()).any(|window| window == NAME)
}

/// A file handed back to the worker for module `module` (`TaskHandOver`)
fn hand_over(module: &str, content: &Uint8Array) -> Result<JsValue, JsValue> {
    let out = Object::new();

    set(&out, "module", &JsValue::from_str(module))?;
    set(&out, "content", content)?;

    Ok(out.into())
}

/// The geometry of a content's Draco primitives, decoded here (`formats::draco`)
#[cfg(feature = "draco")]
fn draco_geometries(bytes: &[u8]) -> Result<Vec<draco::Geometry>, JsValue> {
    task::draco_requests(bytes)
        .and_then(|requests| requests.iter().map(draco::decode).collect())
        .map_err(|e| JsError::new(&e).into())
}

/// None without the Draco decoder: a content that has some is handed over first (`decoders_missing`)
#[cfg(not(feature = "draco"))]
#[expect(clippy::unnecessary_wraps, reason = "the same signature as with the Draco decoder")]
fn draco_geometries(_bytes: &[u8]) -> Result<Vec<isard_graphic_engine::formats::draco::Geometry>, JsValue> {
    Ok(Vec::new())
}

/// A mesh's encoded images taken out, their places left empty (the words then carry their media types only)
fn take_images(images: &mut [(Rc<[u8]>, String)]) -> Vec<(Rc<[u8]>, String)> {
    images
        .iter_mut()
        .map(|(bytes, mime)| (std::mem::replace(bytes, Rc::from(&[][..])), mime.clone()))
        .collect()
}

/// A task's output as JavaScript (`TaskOutput`): its images prepared at once, the browser decoding them side by side
async fn output(
    words: &[u64],
    images: Vec<(Rc<[u8]>, String)>,
    formats: &JsValue,
    compress: bool,
) -> Result<JsValue, JsValue> {
    let block = compress.then(|| block_of(formats)).flatten();
    let preparing: Array = images
        .into_iter()
        .map(|(bytes, mime)| {
            let formats = formats.clone();

            future_to_promise(async move { prepared(&bytes, &mime, &formats, block).await })
        })
        .collect();
    let prepared = Array::from(&JsFuture::from(Promise::all(&preparing)).await?);
    let words = BigUint64Array::from(words);
    let transfer = Array::of1(&words.buffer());

    for image in prepared.iter() {
        let levels = Reflect::get(&image, &"levels".into())?;

        if levels.is_undefined() {
            transfer.push(&image);
        } else {
            for level in Array::from(&levels).iter() {
                transfer.push(
                    &Reflect::get(&level, &"data".into())?
                        .unchecked_into::<Uint8Array>()
                        .buffer(),
                );
            }
        }
    }

    let out = Object::new();

    set(&out, "words", &words)?;
    set(&out, "images", &prepared)?;
    set(&out, "transfer", &transfer)?;

    Ok(out.into())
}

/// The block an opaque image is compressed in: BC1, else ETC1 (read as ETC2 RGB); none where the GPU reads neither
fn block_of(formats: &JsValue) -> Option<texture::Block> {
    let has = |name: &str| Reflect::get(formats, &name.into()).is_ok_and(|v| v.is_truthy());

    if has("s3tc") {
        Some(texture::Block::Bc1)
    } else if has("etc") {
        Some(texture::Block::Etc1)
    } else {
        None
    }
}

/// An image prepared for the GPU: a KTX2 one transcoded, the others decoded by the browser at their size, straight
/// alpha, an opaque one then compressed in `block` (its bitmap closed) where its sides are multiples of 4
async fn prepared(
    bytes: &[u8],
    mime: &str,
    formats: &JsValue,
    block: Option<texture::Block>,
) -> Result<JsValue, JsValue> {
    #[cfg(feature = "ktx2")]
    if mime == "image/ktx2" {
        let has = |name: &str| Reflect::get(formats, &name.into()).is_ok_and(|v| v.is_truthy());
        let wanted = ktx2::Formats {
            astc: has("astc"),
            bptc: has("bptc"),
            etc: has("etc"),
            s3tc: has("s3tc"),
        };
        let transcoded = ktx2::transcode(bytes, wanted).map_err(|e| JsError::new(&e))?;

        return compressed_texture(gl_format(transcoded.format), &transcoded.levels);
    }
    #[cfg(not(feature = "ktx2"))]
    let _ = formats;

    let failed = |e: isard_system::DecodeError| JsValue::from(JsError::new(&e.to_string()));
    let options = web_sys::BlobPropertyBag::new();

    options.set_type(mime);

    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&Array::of1(&Uint8Array::from(bytes)), &options)?;
    let Decoded { image, .. } = Images::new(None, None)
        .decode(blob, DecodeSize::Own)
        .await
        .map_err(failed)?;
    let (width, height) = (image.width(), image.height());

    if let Some(block) = block
        && width % 4 == 0
        && height % 4 == 0
        && let Some(levels) = texture::compress(
            &images::pixels(&image, width, height).map_err(failed)?,
            width,
            height,
            block,
        )
    {
        image.close();

        let format = match block {
            texture::Block::Bc1 => 0x83f0,
            texture::Block::Etc1 => 0x9274,
        };

        return compressed_texture(format, &levels);
    }

    Ok(image.into())
}

/// A texture as JavaScript (`CompressedTexture`)
fn compressed_texture(format: u32, levels: &[texture::Level]) -> Result<JsValue, JsValue> {
    let (texture, out) = (Object::new(), Array::new());

    for level in levels {
        let object = Object::new();

        set(&object, "width", &level.width.into())?;
        set(&object, "height", &level.height.into())?;
        set(&object, "data", &Uint8Array::from(&level.data[..]))?;
        out.push(&object);
    }
    set(&texture, "format", &format.into())?;
    set(&texture, "levels", &out)?;

    Ok(texture.into())
}

/// The WebGL internal format of a transcoded format, as the engine's `CompressedTexture::format` takes it
#[cfg(feature = "ktx2")]
const fn gl_format(format: isard_rhi::memory::BlockFormat) -> u32 {
    use isard_rhi::memory::BlockFormat;

    match format {
        // COMPRESSED_RGBA_ASTC_4x4_KHR
        BlockFormat::Astc4x4 => 0x93b0,
        // COMPRESSED_RGBA_BPTC_UNORM
        BlockFormat::Bc7 => 0x8e8c,
        // COMPRESSED_RGBA8_ETC2_EAC
        BlockFormat::Etc2Rgba => 0x9278,
        // COMPRESSED_RGB8_ETC2
        BlockFormat::Etc2Rgb => 0x9274,
        // COMPRESSED_RGBA_S3TC_DXT5_EXT
        BlockFormat::Bc3 => 0x83f3,
        // COMPRESSED_RGB_S3TC_DXT1_EXT
        BlockFormat::Bc1 => 0x83f0,
        // RGBA8
        BlockFormat::Rgba8 => 0x8058,
    }
}

/// Sets a property of a JavaScript object
fn set(target: &Object, key: &str, value: &JsValue) -> Result<(), JsValue> {
    Reflect::set(target, &JsValue::from_str(key), value).map(|_| ())
}
