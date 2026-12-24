//! The 3D Tiles module (`isard_tiles3d_bg.wasm`): what the decoding workers run of a 3D tile's content task
//! (`isard-layers::city::tiles3d::task`), and of a model layer's glTF binary, each in one call: the file downloaded
//! (a content through the `Fetch` port of `isard-system::web`; a model's by the worker while this module loads, as it
//! is the first task that needs it), decoded, its images prepared for the GPU (decoded by the browser's
//! `createImageBitmap`, the `ImageDecode` port; an opaque one compressed in BC1 or ETC1 where the task asks for it; a
//! KTX2 one transcoded), the words the engine reads back and the images beside them.
//!
//! KTX2 images and SOG files are read only in the modules built with their decoders, loaded with the first file that
//! has some: the KTX2 module (`bindings/ktx2`, feature `ktx2`), the SOG module (`bindings/sog`, feature `sog`). A file
//! this module cannot read is handed back with the name of the module that can (`TaskHandOver`), for the worker to run
//! the same task there on the same bytes. Draco geometry is decoded by the Draco module (`bindings/draco`, the decoder
//! alone, as Cesium's `decodeDraco.js` and three.js's `DRACOLoader`): a file that has some is handed back with its
//! Draco requests, and the worker runs the same task again with their geometry (a KTX2 file's requests come with its
//! hand-over, the two modules loaded side by side). Only the JavaScript boundary is here.

#[cfg(feature = "ktx2")]
use isard_graphic_engine::formats::ktx2;
use isard_graphic_engine::formats::{draco, gltf, texture};
use isard_layers::city::models::file::ModelFormat;
use isard_layers::city::tiles3d::task::{self, Loaded, Tiles3dTask};
use isard_system::web::images;
use isard_system::web::{Browser, rules};
use isard_system::{DecodeSize, FetchError};
use js_sys::{Array, BigUint64Array, Float32Array, Object, Promise, Reflect, Uint8Array, Uint32Array};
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

/** A file this module does not read (KTX2 images, a SOG file), downloaded: run the same task in module `module` with
 * it (a KTX2 one with the geometry of its Draco primitives, `requests`, none or some, decoded by the Draco module
 * loaded beside it); or its Draco primitives, for the Draco module to decode: run the same task again in this module
 * with the file and their geometry */
export type TaskHandOver =
  | { module: 'sog'; content: Uint8Array<ArrayBuffer>; requests?: undefined }
  | {
      module: 'ktx2' | 'draco';
      content: Uint8Array<ArrayBuffer>;
      requests: import('./isard_draco.js').DracoRequest[];
    };
"#;

/// A 3D tile's task (`input`: `Tiles3dTask::to_bytes`) run: its content downloaded (or `content`, handed over by
/// another module, with the geometry of its Draco primitives in `draco`), the tile's children or the tile decoded, its
/// images prepared for the GPU in `formats`
/// (`TextureFormats`, the opaque ones compressed where `Tiles3dTask::compress`); nothing at its URL or a URL the
/// page's rules refuse said in the words. A content with what this module does not decode is handed back
/// (`TaskHandOver`)
///
/// # Errors
///
/// `input` is not a task's, the download failed (`isard: <url>: HTTP <status>`, no answer, aborted), or the content or
/// one of its images does not decode
#[wasm_bindgen(js_name = runTiles3dTask, unchecked_return_type = "Promise<TaskOutput | TaskHandOver>")]
pub fn run_tiles3d_task(
    input: &[u8],
    signal: web_sys::AbortSignal,
    #[wasm_bindgen(unchecked_param_type = "TextureFormats")] formats: JsValue,
    content: Option<Uint8Array>,
    #[wasm_bindgen(unchecked_param_type = "import('./isard_draco.js').DracoGeometry[] | undefined")] draco: JsValue,
) -> Promise {
    let task = Tiles3dTask::from_bytes(input).map(|task| Run::Tile(task, signal));

    future_to_promise(run(task, formats, content, draco))
}

/// A model layer's glTF binary (`input`: `ModelFormat::task_input`, its URL) run: `content`, the file the worker
/// downloaded while this module loaded (and the geometry of its Draco primitives in `draco`, once decoded), decoded at
/// rest, y-up turned to z-up (as natively, `city::models::file::decode`), its images prepared for the GPU (never
/// compressed). A file with what this module does not decode is handed back (`TaskHandOver`)
///
/// # Errors
///
/// `input` is not a glTF binary's, or the file or one of its images does not decode
#[wasm_bindgen(js_name = runModelTask, unchecked_return_type = "Promise<TaskOutput | TaskHandOver>")]
pub fn run_model_task(
    input: &[u8],
    #[wasm_bindgen(unchecked_param_type = "TextureFormats")] formats: JsValue,
    content: Uint8Array,
    #[wasm_bindgen(unchecked_param_type = "import('./isard_draco.js').DracoGeometry[] | undefined")] draco: JsValue,
) -> Promise {
    let model = match ModelFormat::read_task_input(input) {
        Ok((ModelFormat::Glb, url)) => Ok(Run::Model(url.to_owned())),
        Ok(_) => Err("runModelTask: a glTF binary only".to_owned()),
        Err(error) => Err(error),
    };

    future_to_promise(run(model, formats, Some(content), draco))
}

/// What a run decodes: a 3D tile's content (its task, the page's abort for its download) or a model's glTF binary
/// (its URL, for its errors)
enum Run {
    Tile(Tiles3dTask, web_sys::AbortSignal),
    Model(String),
}

/// A run of either task, one future for both exports (one state machine in the module, not one per export): the
/// content downloaded where none is given, handed back (`TaskHandOver`) or decoded, then its images prepared
async fn run(
    run: Result<Run, String>,
    formats: JsValue,
    content: Option<Uint8Array>,
    draco: JsValue,
) -> Result<JsValue, JsValue> {
    let run = run.map_err(|e| JsError::new(&e))?;
    let content = match (content, &run) {
        (Some(content), _) => Ok(Some(content)),
        (None, Run::Tile(task, signal)) => task::download(&Browser::new(Some(signal.clone())), task).await,
        (None, Run::Model(url)) => return Err(JsError::new(&format!("{url}: no file given")).into()),
    };
    let (words, images, compress) = match content {
        Ok(Some(content)) => match decoded(&run, &content, &draco)? {
            Decoded::HandedOver(over) => return Ok(over),
            Decoded::Words(words, images, compress) => (words, images, compress),
        },
        Ok(None) => (Loaded::Missing.to_words(), Vec::new(), false),
        Err(FetchError::Refused) => (Loaded::Refused.to_words(), Vec::new(), false),
        Err(error) => {
            let url = match &run {
                Run::Tile(task, _) => &task.url,
                Run::Model(url) => url,
            };

            return Err(JsError::new(&format!("isard: {url}: {error}")).into());
        }
    };

    output(&words, images, &formats, compress).await
}

/// A run's file decoded, or handed back
enum Decoded {
    /// To run again in another module, or with its Draco geometry (`TaskHandOver`)
    HandedOver(JsValue),
    /// Its words, its images taken out, and whether its opaque images are compressed
    Words(Box<[u64]>, Vec<(Rc<[u8]>, String)>, bool),
}

/// `content` decoded as `run` asks, with the geometry of its Draco primitives (`draco`, once decoded); handed back
/// where this module lacks a decoder or the Draco module has to decode its geometry first
fn decoded(run: &Run, content: &Uint8Array, draco: &JsValue) -> Result<Decoded, JsValue> {
    let bytes = content.to_vec();
    let missing = decoders_missing(&bytes);
    // A KTX2 file's Draco requests read here too: the KTX2 and Draco modules then load side by side, never one after
    // the other
    let requests = if draco.is_undefined() && missing != Some("sog") {
        task::draco_requests(&bytes).map_err(|e| JsError::new(&e))?
    } else {
        Vec::new()
    };

    match missing {
        Some("sog") => return hand_over("sog", content, None).map(Decoded::HandedOver),
        Some(module) => return hand_over(module, content, Some(&requests)).map(Decoded::HandedOver),
        None if !requests.is_empty() => return hand_over("draco", content, Some(&requests)).map(Decoded::HandedOver),
        None => {}
    }

    let geometries = draco_geometries(draco)?;

    match run {
        Run::Tile(task, _) => {
            let mut loaded = task::run(task, &bytes, &geometries).map_err(|e| JsError::new(&e))?;
            let images = match &mut loaded {
                Loaded::Tile(mesh) => take_images(&mut mesh.images),
                Loaded::Children(_) | Loaded::Missing | Loaded::Refused => Vec::new(),
            };

            Ok(Decoded::Words(loaded.to_words(), images, task.compress))
        }
        Run::Model(url) => {
            let mut mesh = gltf::decode(&bytes, &gltf::y_up_to_z_up(), &geometries, &[])
                .map_err(|e| JsError::new(&format!("{url}: {e}")))?;
            let images = take_images(&mut mesh.images);

            Ok(Decoded::Words(mesh.to_words(), images, false))
        }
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

/// The module built with what this one leaves out of a file, None where this one reads all of it: a SOG file, KTX2
/// images (`KHR_texture_basisu`, listed in its glTF's `extensionsUsed`: the name searched in the bytes, never a
/// second reading of its JSON). Draco geometry is the Draco module's (`hand_over`)
fn decoders_missing(bytes: &[u8]) -> Option<&'static str> {
    if !cfg!(feature = "sog") && task::is_zip(bytes) {
        return Some("sog");
    }
    if !cfg!(feature = "ktx2") && uses_ktx2(bytes) {
        return Some("ktx2");
    }

    None
}

/// Whether a content or a glTF binary names `KHR_texture_basisu` (a JSON document never has images)
fn uses_ktx2(bytes: &[u8]) -> bool {
    const NAME: &[u8] = b"KHR_texture_basisu";

    !task::is_json(bytes) && bytes.windows(NAME.len()).any(|window| window == NAME)
}

/// A file handed back to the worker for module `module` (`TaskHandOver`), with its Draco primitives (`requests`) for
/// the Draco module to decode
fn hand_over(module: &str, content: &Uint8Array, requests: Option<&[draco::Request]>) -> Result<JsValue, JsValue> {
    let out = Object::new();

    set(&out, "module", &JsValue::from_str(module))?;
    set(&out, "content", content)?;

    if let Some(requests) = requests {
        let list = Array::new();

        for request in requests {
            let object = Object::new();

            set(&object, "mesh", &(request.mesh as u32).into())?;
            set(&object, "primitive", &(request.primitive as u32).into())?;
            set(&object, "data", &Uint8Array::from(&request.data[..]))?;
            set(&object, "position", &request.position.into())?;
            for (key, value) in [("uv", request.uv), ("color", request.color), ("normal", request.normal)] {
                if let Some(id) = value {
                    set(&object, key, &id.into())?;
                }
            }
            if request.points {
                set(&object, "points", &true.into())?;
            }
            list.push(&object);
        }
        set(&out, "requests", &list)?;
    }

    Ok(out.into())
}

/// The Draco geometries the worker gives back (`DracoGeometry`, from the Draco module), none when undefined
fn draco_geometries(value: &JsValue) -> Result<Vec<draco::Geometry>, JsValue> {
    if value.is_undefined() {
        return Ok(Vec::new());
    }

    Array::from(value)
        .iter()
        .map(|geometry| {
            let get = |key: &str| Reflect::get(&geometry, &key.into());
            let index = |key: &str| -> Result<usize, JsValue> {
                get(key)?
                    .as_f64()
                    .map(|v| v as usize)
                    .ok_or_else(|| JsError::new(&format!("DracoGeometry without {key}")).into())
            };
            let floats = |key: &str| -> Result<Vec<f32>, JsValue> {
                let value = get(key)?;

                if value.is_undefined() {
                    return Ok(Vec::new());
                }

                Ok(value.dyn_into::<Float32Array>()?.to_vec())
            };
            // Points have no triangles
            let indices = get("indices")?;

            Ok(draco::Geometry {
                mesh: index("mesh")?,
                primitive: index("primitive")?,
                positions: floats("positions")?,
                uvs: floats("uvs")?,
                indices: if indices.is_undefined() {
                    Vec::new()
                } else {
                    indices.dyn_into::<Uint32Array>()?.to_vec()
                },
                colors: floats("colors")?,
                normals: floats("normals")?,
            })
        })
        .collect()
}

/// A mesh's encoded images taken out, their places left empty (the words then carry their media types only)
fn take_images(images: &mut [(Rc<[u8]>, String)]) -> Vec<(Rc<[u8]>, String)> {
    images
        .iter_mut()
        .map(|(bytes, mime)| (std::mem::replace(bytes, Rc::from(&[][..])), mime.clone()))
        .collect()
}

/// A task's output as JavaScript (`TaskOutput`): its images prepared, the browser decoding them side by side (their
/// decodings started at once and awaited together), the opaque ones then compressed in the GPU's block where asked
async fn output(
    words: &[u64],
    images: Vec<(Rc<[u8]>, String)>,
    formats: &JsValue,
    compress: bool,
) -> Result<JsValue, JsValue> {
    let block = compress.then(|| block_of(formats)).flatten();
    let started = images
        .iter()
        .map(|(bytes, mime)| started(bytes, mime, formats))
        .collect::<Result<Array, JsValue>>()?;
    let decoded = JsFuture::from(Promise::all(&started))
        .await
        .map_err(|e| JsError::new(&images::unreadable(&e).to_string()))?;
    let prepared = Array::from(&decoded)
        .iter()
        .map(|image| match block {
            Some(block) if image.is_instance_of::<web_sys::ImageBitmap>() => compressed(image.unchecked_into(), block),
            _ => Ok(image),
        })
        .collect::<Result<Array, JsValue>>()?;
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

/// An image's preparation started: a KTX2 one transcoded at once (a resolved promise), the others' decoding by the
/// browser at their size, straight alpha (`images::decoding`)
fn started(bytes: &[u8], mime: &str, formats: &JsValue) -> Result<JsValue, JsValue> {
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

    let options = web_sys::BlobPropertyBag::new();

    options.set_type(mime);

    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&Array::of1(&Uint8Array::from(bytes)), &options)?;

    images::decoding(&blob, DecodeSize::Own)
        .map(Into::into)
        .map_err(|e| JsError::new(&e.to_string()).into())
}

/// A decoded image compressed in `block` (its bitmap closed) where it is opaque and its sides are multiples of 4; the
/// bitmap as it is otherwise
fn compressed(image: web_sys::ImageBitmap, block: texture::Block) -> Result<JsValue, JsValue> {
    let (width, height) = (image.width(), image.height());

    if width % 4 != 0 || height % 4 != 0 {
        return Ok(image.into());
    }

    let pixels = images::pixels(&image, width, height).map_err(|e| JsError::new(&e.to_string()))?;
    let Some(levels) = texture::compress(&pixels, width, height, block) else {
        return Ok(image.into());
    };

    image.close();

    let format = match block {
        texture::Block::Bc1 => 0x83f0,
        texture::Block::Etc1 => 0x9274,
    };

    compressed_texture(format, &levels)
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
