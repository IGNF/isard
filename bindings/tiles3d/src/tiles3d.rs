//! The 3D Tiles module (`isard_tiles3d_bg.wasm`): what the decoding workers run of a 3D tile's content task
//! (`isard-layers::city::tiles3d::task`), and of a model layer's glTF binary. A task's content is downloaded through the
//! `Fetch` port of `isard-system::web` (`downloadTiles3dContent`), its Draco primitives listed for the Draco module
//! (`dracoRequests`), then the task run (`runTiles3dTask`): the words the engine reads back (`Loaded::to_words`), and
//! the tile's images apart, still encoded, for the worker to prepare for the GPU (decoded, compressed in BC1 or ETC1:
//! `compressImage`, or KTX2 transcoded) and hand over beside the words. Only the JavaScript boundary is here.

use isard_graphic_engine::formats::{draco, gltf, texture};
use isard_layers::city::tiles3d::task::{self, Loaded, Tiles3dTask};
use isard_system::FetchError;
use isard_system::web::{Browser, rules};
use js_sys::{Array, BigUint64Array, Float32Array, Object, Reflect, Uint8Array, Uint32Array};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** A content's or a model's image, still encoded, by its index in the mesh's images */
export interface EncodedImage {
  data: Uint8Array<ArrayBuffer>;
  /** Its media type (`image/jpeg`, `image/png`, `image/webp`, `image/ktx2`) */
  mime: string;
}

/** What a task gave: its words for the engine (`Loaded::to_words`, a model's `Mesh::to_words`), its images emptied
 * there and given apart, one per index of the mesh's images, and whether the opaque ones are compressed for the GPU
 * (`Tiles3dTask::compress`; never a model's) */
export interface TaskOutput {
  words: BigUint64Array<ArrayBuffer>;
  images: EncodedImage[];
  compress: boolean;
}
"#;

/// The content of a 3D tile's task (`input`: `Tiles3dTask::to_bytes`) downloaded: its bytes, or, when there is nothing
/// to decode, the task's words already (nothing at its URL: `Loaded::Missing`; a URL the page's rules refuse:
/// `Loaded::Refused`)
///
/// # Errors
///
/// `input` is not a task's, or the download failed: `isard: <url>: HTTP <status>`, no answer, aborted
#[wasm_bindgen(
    js_name = downloadTiles3dContent,
    unchecked_return_type = "Uint8Array<ArrayBuffer> | BigUint64Array<ArrayBuffer>"
)]
pub async fn download_tiles3d_content(input: Vec<u8>, signal: web_sys::AbortSignal) -> Result<JsValue, JsError> {
    let task = Tiles3dTask::from_bytes(&input).map_err(|e| JsError::new(&e))?;
    let browser = Browser::new(Some(signal));
    let loaded = match task::download(&browser, &task).await {
        Ok(Some(body)) => return Ok(body.into()),
        Ok(None) => Loaded::Missing,
        Err(FetchError::Refused) => Loaded::Refused,
        Err(error) => return Err(JsError::new(&format!("isard: {}: {error}", task.url))),
    };

    Ok(BigUint64Array::from(&loaded.to_words()[..]).into())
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

/// The Draco-compressed primitives of a content or a glTF binary, for the Draco module to decode before
/// `runTiles3dTask` or `decodeModel` (none in a JSON document or a SOG file)
///
/// # Errors
///
/// A malformed container
#[wasm_bindgen(js_name = dracoRequests, unchecked_return_type = "import('./isard_draco.js').DracoRequest[]")]
pub fn draco_requests(bytes: &[u8]) -> Result<Array, JsValue> {
    let out = Array::new();

    for request in task::draco_requests(bytes).map_err(|e| JsError::new(&e))? {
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
        out.push(&object);
    }

    Ok(out)
}

/// A 3D tile's task run on its downloaded content (`task::run`): the tile's children, or the tile decoded with the
/// geometry of its Draco primitives (`draco`, from `dracoRequests`)
///
/// # Errors
///
/// `input` is not a task's, a Draco geometry is malformed, or the content does not decode
#[wasm_bindgen(js_name = runTiles3dTask, unchecked_return_type = "TaskOutput")]
pub fn run_tiles3d_task(
    input: &[u8],
    bytes: &[u8],
    #[wasm_bindgen(unchecked_param_type = "import('./isard_draco.js').DracoGeometry[] | undefined")] draco: &JsValue,
) -> Result<Object, JsValue> {
    let task = Tiles3dTask::from_bytes(input).map_err(|e| JsError::new(&e))?;
    let mut loaded = task::run(&task, bytes, &draco_geometries(draco)?).map_err(|e| JsError::new(&e))?;
    let images = match &mut loaded {
        Loaded::Tile(mesh) => take_images(&mut mesh.images),
        Loaded::Children(_) | Loaded::Missing | Loaded::Refused => Vec::new(),
    };

    output(&loaded.to_words(), images, task.compress)
}

/// Whether a content is a SOG file of Gaussian splats (a zip), which the SOG module reads
#[wasm_bindgen(js_name = isSogFile)]
#[must_use]
pub fn is_sog_file(bytes: &[u8]) -> bool {
    task::is_zip(bytes)
}

/// A model layer's glTF binary decoded at rest, y-up turned to z-up (as natively, `city::models::file::decode`), with
/// the geometry of its Draco primitives (`draco`, from `dracoRequests`): its mesh's words (`Mesh::to_words`)
///
/// # Errors
///
/// A Draco geometry is malformed, or the file is not a glTF binary that decodes
#[wasm_bindgen(js_name = decodeModel, unchecked_return_type = "TaskOutput")]
pub fn decode_model(
    bytes: &[u8],
    #[wasm_bindgen(unchecked_param_type = "import('./isard_draco.js').DracoGeometry[] | undefined")] draco: &JsValue,
) -> Result<Object, JsValue> {
    let mut mesh =
        gltf::decode(bytes, &gltf::y_up_to_z_up(), &draco_geometries(draco)?, &[]).map_err(|e| JsError::new(&e))?;
    let images = take_images(&mut mesh.images);

    output(&mesh.to_words(), images, false)
}

/// An image's pixels (RGBA8, `width` × `height`) compressed for the GPU with its mip levels (`texture::compress`):
/// `format` the WebGL internal format, BC1 (`0x83f0`) or ETC2 RGB (`0x9274`, in ETC1 blocks); undefined for an image
/// with transparent pixels or sides that are not multiples of 4
///
/// # Errors
///
/// Another format
#[wasm_bindgen(js_name = compressImage, unchecked_return_type = "import('./isard_ktx2.js').CompressedTexture | undefined")]
pub fn compress_image(pixels: &[u8], width: u32, height: u32, format: u32) -> Result<JsValue, JsValue> {
    let block = match format {
        0x83f0 => texture::Block::Bc1,
        0x9274 => texture::Block::Etc1,
        _ => return Err(JsError::new("compressImage: BC1 or ETC2 RGB only").into()),
    };
    let Some(levels) = texture::compress(pixels, width, height, block) else {
        return Ok(JsValue::UNDEFINED);
    };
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

/// A mesh's encoded images taken out, their places left empty (the words then carry their media types only)
fn take_images(images: &mut [(Rc<[u8]>, String)]) -> Vec<(Rc<[u8]>, String)> {
    images
        .iter_mut()
        .map(|(bytes, mime)| (std::mem::replace(bytes, Rc::from(&[][..])), mime.clone()))
        .collect()
}

/// A task's output as JavaScript (`TaskOutput`)
fn output(words: &[u64], images: Vec<(Rc<[u8]>, String)>, compress: bool) -> Result<Object, JsValue> {
    let out = Object::new();
    let list = Array::new();

    for (bytes, mime) in images {
        let image = Object::new();

        set(&image, "data", &Uint8Array::from(&bytes[..]))?;
        set(&image, "mime", &JsValue::from_str(&mime))?;
        list.push(&image);
    }
    set(&out, "words", &BigUint64Array::from(words))?;
    set(&out, "images", &list)?;
    set(&out, "compress", &compress.into())?;

    Ok(out)
}

/// Draco geometries handed over from JavaScript (`DracoGeometry`)
fn draco_geometries(value: &JsValue) -> Result<Vec<draco::Geometry>, JsValue> {
    if value.is_undefined() || value.is_null() {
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

/// Sets a property of a JavaScript object
fn set(target: &Object, key: &str, value: &JsValue) -> Result<(), JsValue> {
    Reflect::set(target, &JsValue::from_str(key), value).map(|_| ())
}
