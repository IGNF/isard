//! A photo standing where it was taken made into a glTF binary (`isard_layers::imagery::photo`), which the SDK's
//! `map.addPhoto` gives the model layer

use isard_layers::imagery::photo::{self, PhotoShape};
use wasm_bindgen::prelude::*;

/// A photo (its JPEG or PNG bytes) as a glTF binary: a flat photo on a frame across its field of view, a 360° photo on
/// a band round its camera, textured by its image, unlit, both sides drawn; its foot at the origin, facing +z (glTF's
/// ahead), as a model stands at its place and heading
///
/// # Errors
///
/// Throws when `shape` is not a photo's shape
#[cfg_attr(isard_api, api(function, module = "imagery"))]
#[wasm_bindgen(js_name = photoModel)]
pub fn photo_model(
    image: &[u8],
    #[cfg_attr(isard_api, api(ts = "Partial<PhotoShape>", json))] shape: &str,
) -> Result<Vec<u8>, JsError> {
    let shape: PhotoShape = serde_json::from_str(shape)?;

    Ok(photo::model(image, &shape))
}
