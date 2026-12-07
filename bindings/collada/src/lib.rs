//! The COLLADA module (`isard_collada_bg.wasm`): COLLADA documents (`addModels({ format: 'collada' })`) read by
//! `isard-graphic-engine::formats::collada` for the decoding workers, fetched with the first COLLADA model, so that
//! the 3D Tiles module every 3D Tiles page loads does not carry the XML reader. The worker asks for the paths of a
//! document's textures (`colladaImages`), fetches them next to it, then decodes the document with their bytes
//! (`decodeCollada`) into a model in words, as the threads hand it over natively (`Mesh::to_words`). Only the
//! JavaScript boundary is here.

use glam::DMat4;
use isard_graphic_engine::formats::collada;
use isard_graphic_engine::formats::gltf::y_up_to_z_up;
use js_sys::Uint8Array;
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

/// A COLLADA document decoded into a model in words (`Mesh::to_words`), as the threads hand it over natively
/// (`isard_layers::city::models::file`), which the engine reads back and whose images the page decodes: `paths` and
/// `images` its textures' paths (`colladaImages`) and the bytes of each (empty when it could not be fetched: its
/// material takes its color), `transform` its world matrix (16 numbers), its y-up turned to the map's z-up
///
/// # Errors
///
/// `transform` without 16 numbers; the document is not XML, not COLLADA, or has no mesh in its scene
#[wasm_bindgen(js_name = decodeCollada, unchecked_return_type = "BigUint64Array<ArrayBuffer>")]
pub fn decode_collada(
    document: &[u8],
    paths: Vec<String>,
    images: Vec<Uint8Array>,
    transform: &[f64],
) -> Result<Box<[u64]>, JsValue> {
    let transform = DMat4::from_cols_slice(transform.get(..16).ok_or("transform: 16 numbers expected")?);
    let images: HashMap<String, Vec<u8>> = paths
        .into_iter()
        .zip(images)
        .map(|(path, bytes)| (path, bytes.to_vec()))
        .collect();

    Ok(collada::decode(document, &images, &(transform * y_up_to_z_up()))?.to_words())
}
