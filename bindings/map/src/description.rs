//! What changes from one description of the map to the next (`isard_map::map::description`) for the SDK's
//! `map.setSpec` (`map/description-state.ts` applies it)

use isard_map::map::description::{Changes, Key, changes};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

/// What changes from one description of the map to the next
#[cfg(isard_api)]
#[api(object, module = "map")]
pub struct DescriptionChanges {
    /// The scene's settings whose value changed, given, or left out
    #[api(ts = "string[]")]
    scene: Vec<String>,
    /// The camera's keys the next description gives away from the camera as it stands
    #[api(ts = "('center' | 'zoom' | 'pitch' | 'bearing')[]")]
    camera: Vec<String>,
    /// The controls' descriptions changed
    controls: bool,
    /// For each layer of the next description, the index of the previous layer it is (-1 for a new one)
    #[api(ts = "number[]")]
    previous: Vec<i32>,
    /// For each layer of the next description, whether its description is the previous one's
    #[api(ts = "boolean[]")]
    same: Vec<bool>,
    /// The indices of the previous layers that are no longer there
    #[api(ts = "number[]")]
    removed: Vec<i32>,
}

/// What changes from the description `previous` to `next` (JSON texts), the camera standing at `camera` (JSON of its
/// `center`, `zoom`, `pitch`, `bearing`). A value that JSON cannot hold crosses as `{ "$identity": n }`, the same `n`
/// for the same object. A layer is the previous one of the same `id`, else of its type at the same place among those
/// of its type
///
/// # Errors
/// A text that is not JSON
#[cfg_attr(isard_api, api(function, module = "map", returns = "DescriptionChanges"))]
#[wasm_bindgen(js_name = descriptionChanges)]
pub fn description_changes(previous: &str, next: &str, camera: &str) -> Result<String, JsError> {
    let read = |text: &str| serde_json::from_str::<Value>(text).map_err(|error| JsError::new(&error.to_string()));
    let found = changes(&read(previous)?, &read(next)?, &read(camera)?);

    Ok(written(&found).to_string())
}

/// The changes as the SDK reads them
fn written(found: &Changes) -> Value {
    let names = |keys: &[Key]| keys.iter().map(|key| key.name()).collect::<Vec<_>>();

    json!({
        "scene": names(&found.scene),
        "camera": names(&found.camera),
        "controls": found.controls,
        "previous": found.layers.iter().map(|layer| layer.previous.map_or(-1, |index| index as i64)).collect::<Vec<_>>(),
        "same": found.layers.iter().map(|layer| layer.same).collect::<Vec<_>>(),
        "removed": found.removed,
    })
}
