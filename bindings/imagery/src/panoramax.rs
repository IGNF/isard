//! Panoramax's photos and sequences (`isard_layers::imagery::panoramax`) for the SDK: read from its STAC API through
//! the page's `fetch` (`isard-system::web`, with the page's request rules), each answer crossing as JSON, the facade
//! reading it back (`imagery/module.api.ts`)

use isard_layers::imagery::panoramax::{self, Picture, SequenceOptions};
use isard_system::web::{Browser, rules};
use wasm_bindgen::prelude::*;

/// A Panoramax photo by its id (a picture's `id` in its tiles), from the instance's STAC API (`api`, default the
/// IGN's)
///
/// # Errors
///
/// `isard: …`: the request failed, or the instance has no such photo
#[cfg_attr(
    isard_api,
    api(function, module = "imagery", json, returns = "PanoramaxPicture")
)]
#[wasm_bindgen(js_name = panoramaxPicture)]
pub async fn panoramax_picture(id: String, api: Option<String>) -> Result<String, JsError> {
    let picture = panoramax::picture(&Browser::new(None), &id, api.as_deref())
        .await
        .map_err(|error| JsError::new(&format!("isard: {error}")))?;

    Ok(serde_json::to_string(&picture)?)
}

/// The photos of a Panoramax sequence in their order (its STAC items, page after page), `max` at most (default 2000):
/// from its first, or `around` a photo (the page holding it, then those before and after)
///
/// # Errors
///
/// `isard: …`: a page could not be read
#[cfg_attr(
    isard_api,
    api(function, module = "imagery", json, returns = "PanoramaxPicture[]")
)]
#[wasm_bindgen(js_name = panoramaxSequence)]
pub async fn panoramax_sequence(
    sequence: String,
    #[cfg_attr(isard_api, api(json, ts = "PanoramaxSequenceOptions"))] options: Option<String>,
) -> Result<String, JsError> {
    let options: SequenceOptions = options.as_deref().map(serde_json::from_str).transpose()?.unwrap_or_default();
    let pictures = panoramax::sequence(&Browser::new(None), &sequence, &options)
        .await
        .map_err(|error| JsError::new(&format!("isard: {error}")))?;

    Ok(serde_json::to_string(&pictures)?)
}

/// A Panoramax photo as `map.addPhoto` takes it: its image of 2048 pixels across, where it was taken, facing its way
///
/// # Errors
///
/// Throws when `picture` is not a photo
#[cfg_attr(isard_api, api(function, module = "imagery", json, returns = "PanoramaxPhoto"))]
#[wasm_bindgen(js_name = panoramaxPhoto)]
pub fn panoramax_photo(
    #[cfg_attr(isard_api, api(json, ts = "PanoramaxPicture"))] picture: &str,
) -> Result<String, JsError> {
    let picture: Picture = serde_json::from_str(picture)?;

    Ok(serde_json::to_string(&panoramax::photo(&picture))?)
}

/// The 360° photos of a sequence as `map.addPanoramas({ photos })` takes them: their images of 2048 pixels across,
/// where they were taken, their middles facing their headings
///
/// # Errors
///
/// Throws when `pictures` are not photos
#[cfg_attr(isard_api, api(function, module = "imagery", json, returns = "PanoramaPhoto[]"))]
#[wasm_bindgen(js_name = panoramaxPanoramas)]
pub fn panoramax_panoramas(
    #[cfg_attr(isard_api, api(json, ts = "readonly PanoramaxPicture[]"))] pictures: &str,
) -> Result<String, JsError> {
    let pictures: Vec<Picture> = serde_json::from_str(pictures)?;

    Ok(serde_json::to_string(&panoramax::panoramas(&pictures))?)
}

/// Panoramax's style of an instance (`api`, default the IGN's): its sequences (lines), its photos (circles, from zoom
/// 15: their `id`, `heading`, `type`: `flat` or `equirectangular`, `ts`) and their density far away, for
/// `map.vectorTiles({ style })`
#[cfg_attr(isard_api, api(function, module = "imagery"))]
#[wasm_bindgen(js_name = panoramaxStyle)]
#[must_use]
#[expect(
    clippy::needless_pass_by_value,
    reason = "wasm-bindgen takes an optional text as a String"
)]
pub fn panoramax_style(api: Option<String>) -> String {
    panoramax::style(api.as_deref())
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
