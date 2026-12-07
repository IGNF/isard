//! The COLLADA module (`isard_collada_bg.wasm`): COLLADA documents (`addModels({ format: 'collada' })`) read by
//! `isard-graphic-engine::formats::collada` for the decoding workers, fetched with the first COLLADA model, so that
//! the 3D Tiles module every 3D Tiles page loads does not carry the XML reader. The worker asks for the paths of a
//! document's textures (`colladaImages`), fetches them next to it, then decodes the document with their bytes
//! (`decodeCollada`) into the same object the 3D Tiles module's `decodeTile` gives. Only the JavaScript boundary is here.

use glam::DMat4;
use isard_graphic_engine::formats::collada;
use isard_graphic_engine::formats::gltf::{Mesh, y_up_to_z_up};
use isard_graphic_engine::renderer::meshes::vertices;
use js_sys::{Array, Float32Array, Float64Array, Object, Reflect, Uint8Array, Uint16Array, Uint32Array};
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

/// The paths of the textures a COLLADA document uses, as written in it, to fetch next to it before `decodeCollada`
///
/// # Errors
///
/// Not XML
#[wasm_bindgen(js_name = colladaImages)]
pub fn collada_images(document: &[u8]) -> Result<Vec<String>, JsValue> {
    Ok(collada::image_paths(document)?)
}

/// A COLLADA document decoded as the 3D Tiles module's `decodeTile` decodes a glTF binary, the same object out:
/// `paths` and `images` its textures' paths (`colladaImages`) and the bytes of each (empty when it could not be
/// fetched: its material takes its color); `transform` its world matrix (16 numbers), `y_up` to turn its y-up to z-up
///
/// # Errors
///
/// `transform` without 16 numbers; the document is not XML, not COLLADA, or has no mesh in its scene
#[wasm_bindgen(js_name = decodeCollada, unchecked_return_type = "import('./isard_tiles3d.js').EncodedTile")]
pub fn decode_collada(
    document: &[u8],
    paths: Vec<String>,
    images: Vec<Uint8Array>,
    transform: &[f64],
    y_up: bool,
) -> Result<Object, JsValue> {
    let transform = DMat4::from_cols_slice(transform.get(..16).ok_or("transform: 16 numbers expected")?);
    let root = if y_up { transform * y_up_to_z_up() } else { transform };
    let images: HashMap<String, Vec<u8>> = paths
        .into_iter()
        .zip(images)
        .map(|(path, bytes)| (path, bytes.to_vec()))
        .collect();
    let mesh = collada::decode(document, &images, &root)?;

    tile_object(&mesh)
}

/// A decoded document as JavaScript (`EncodedTile`): its anchor and its primitives, each with its vertices (x, y, z,
/// u, v), its indices (16 bits where they fit), its image and its color; no points, splats or features
fn tile_object(mesh: &Mesh) -> Result<Object, JsValue> {
    let out = Object::new();
    let set = |target: &Object, key: &str, value: &JsValue| Reflect::set(target, &key.into(), value).map(|_| ());
    // One array per image, shared by the primitives that use it
    let images: Vec<Uint8Array> = mesh
        .images
        .iter()
        .map(|(bytes, _)| Uint8Array::from(&bytes[..]))
        .collect();
    let primitives = Array::new();

    for primitive in &mesh.primitives {
        let object = Object::new();

        set(
            &object,
            "vertices",
            &Float32Array::from(&vertices::interleaved(primitive)[..]),
        )?;
        match vertices::short_indices(&primitive.indices, primitive.positions.len() / 3) {
            Some(short) => set(&object, "indices", &Uint16Array::from(&short[..]))?,
            None => set(&object, "indices", &Uint32Array::from(&primitive.indices[..]))?,
        }
        if let Some(image) = primitive.image {
            set(&object, "image", &images[image])?;
            set(&object, "mime", &mesh.images[image].1.as_str().into())?;
        }
        if primitive.color.iter().any(|&c| c < 1.0) {
            set(&object, "color", &Float32Array::from(&primitive.color[..]))?;
        }

        primitives.push(&object);
    }

    set(&out, "anchor", &Float64Array::from(&mesh.anchor.to_array()[..]))?;
    set(&out, "primitives", &primitives)?;
    set(&out, "points", &Array::new())?;
    set(&out, "splats", &Array::new())?;

    Ok(out)
}
