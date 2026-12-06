//! A map's description (the options of `GeoMap.create` that are data, what `map.toSpec` gives and `map.setSpec` takes)
//! and what changes from one description to the next: the scene's settings, the camera, the controls, each layer kept,
//! changed or new, the layers gone. The page applies the changes (`map/description-state.ts`); its JSON Schema is
//! made from the type the SDK is generated with from `Key`.
//!
//! A description arrives as JSON. What the page cannot write as JSON (a function, typed arrays, a layer's data given
//! as an object) arrives as `{ "$identity": n }`, the same `n` for the same object: two such values are the same when
//! they are the same object.

use serde_json::Value;

/// The keys of a map's description, in the order of the SDK's `MapDescription`: the scene's settings, the camera, the
/// layers, the controls
#[cfg_attr(isard_api, api(description))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    /// The preset whose settings the description's own complete
    Preset,
    /// The body the map is drawn on
    Body,
    /// The camera's center
    Center,
    /// The camera's zoom
    Zoom,
    /// The camera's pitch
    Pitch,
    /// The camera's bearing
    Bearing,
    /// The projection
    Projection,
    /// The basemap
    Basemap,
    /// The basemap's hillshade
    Hillshade,
    /// The relief
    Terrain,
    /// The atmosphere
    Atmosphere,
    /// The sky
    Sky,
    /// The color behind the map
    Background,
    /// The sun casting shadows
    Sun,
    /// The quality settings
    Quality,
    /// When the tiles are loaded
    Loading,
    /// The frame rate aimed at
    TargetFrameRate,
    /// The lowest zoom
    MinZoom,
    /// The highest zoom
    MaxZoom,
    /// The highest pitch
    MaxPitch,
    /// What the camera does not go through
    Collisions,
    /// The orthographic view
    Orthographic,
    /// The layers, from the bottom up
    Layers,
    /// The controls
    Controls,
}

/// The camera's keys
const CAMERA: [Key; 4] = [Key::Center, Key::Zoom, Key::Pitch, Key::Bearing];

/// The scene's settings: the keys that are neither the camera, the layers nor the controls
const SCENE: [Key; 18] = [
    Key::Preset,
    Key::Body,
    Key::Projection,
    Key::Basemap,
    Key::Hillshade,
    Key::Terrain,
    Key::Atmosphere,
    Key::Sky,
    Key::Background,
    Key::Sun,
    Key::Quality,
    Key::Loading,
    Key::TargetFrameRate,
    Key::MinZoom,
    Key::MaxZoom,
    Key::MaxPitch,
    Key::Collisions,
    Key::Orthographic,
];

impl Key {
    /// The key as the description writes it
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Key::Preset => "preset",
            Key::Body => "body",
            Key::Center => "center",
            Key::Zoom => "zoom",
            Key::Pitch => "pitch",
            Key::Bearing => "bearing",
            Key::Projection => "projection",
            Key::Basemap => "basemap",
            Key::Hillshade => "hillshade",
            Key::Terrain => "terrain",
            Key::Atmosphere => "atmosphere",
            Key::Sky => "sky",
            Key::Background => "background",
            Key::Sun => "sun",
            Key::Quality => "quality",
            Key::Loading => "loading",
            Key::TargetFrameRate => "targetFrameRate",
            Key::MinZoom => "minZoom",
            Key::MaxZoom => "maxZoom",
            Key::MaxPitch => "maxPitch",
            Key::Collisions => "collisions",
            Key::Orthographic => "orthographic",
            Key::Layers => "layers",
            Key::Controls => "controls",
        }
    }
}

/// A layer of the next description: the previous layer it is, if any, and whether its description stayed the same
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LayerChange {
    /// Its index among the previous description's layers; none for a new layer
    pub previous: Option<usize>,
    /// Its description is the previous one's: the layer is kept as it is
    pub same: bool,
}

/// What changes from one description to the next
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Changes {
    /// The scene's settings whose value changed, given, or left out
    pub scene: Vec<Key>,
    /// The camera's keys the next description gives away from the camera as it stands
    pub camera: Vec<Key>,
    /// The controls' descriptions changed
    pub controls: bool,
    /// Each layer of the next description
    pub layers: Vec<LayerChange>,
    /// The indices of the previous layers that are no longer there
    pub removed: Vec<usize>,
}

/// What changes from `previous` to `next`, the camera standing at `camera` (its `center`, `zoom`, `pitch`, `bearing`).
/// A layer is the previous one of the same `id`; without one, the previous one of its type at the same place among
/// those of its type.
#[must_use]
pub fn changes(previous: &Value, next: &Value, camera: &Value) -> Changes {
    let scene = SCENE
        .into_iter()
        .filter(|key| previous.get(key.name()) != next.get(key.name()))
        .collect();
    let camera = CAMERA
        .into_iter()
        .filter(|key| {
            next.get(key.name())
                .is_some_and(|value| Some(value) != camera.get(key.name()))
        })
        .collect();
    let controls = list(previous, Key::Controls) != list(next, Key::Controls);
    let previous_layers = list(previous, Key::Layers);
    let next_layers = list(next, Key::Layers);
    let mut previous_keys: Vec<Option<String>> = layer_keys(previous_layers).into_iter().map(Some).collect();
    let layers = layer_keys(next_layers)
        .into_iter()
        .zip(next_layers)
        .map(|(key, layer)| {
            let found = previous_keys
                .iter()
                .position(|known| known.as_deref() == Some(key.as_str()));

            match found {
                Some(index) => {
                    // Each previous layer is found once
                    previous_keys[index] = None;
                    LayerChange {
                        previous: Some(index),
                        same: previous_layers[index] == *layer,
                    }
                }
                None => LayerChange {
                    previous: None,
                    same: false,
                },
            }
        })
        .collect();
    let removed = previous_keys
        .iter()
        .enumerate()
        .filter(|(_, key)| key.is_some())
        .map(|(index, _)| index)
        .collect();

    Changes {
        scene,
        camera,
        controls,
        layers,
        removed,
    }
}

/// A list of a description (its layers, its controls); empty when left out
fn list(description: &Value, key: Key) -> &[Value] {
    description
        .get(key.name())
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// How a description finds each layer again: `id:<its id>`, else `<its type>:<its place among those of its type>`
fn layer_keys(layers: &[Value]) -> Vec<String> {
    let mut counts: Vec<(&str, usize)> = Vec::new();

    layers
        .iter()
        .map(|layer| {
            if let Some(id) = layer.get("id") {
                return match id.as_str() {
                    Some(text) => format!("id:{text}"),
                    None => format!("id:{id}"),
                };
            }

            let kind = layer.get("type").and_then(Value::as_str).unwrap_or("");
            let place = if let Some((_, count)) = counts.iter_mut().find(|(known, _)| *known == kind) {
                *count += 1;
                *count - 1
            } else {
                counts.push((kind, 1));
                0
            };

            format!("{kind}:{place}")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn layers_without_an_id_are_found_by_their_type_and_place() {
        let keys = layer_keys(&[
            json!({ "type": "raster" }),
            json!({ "type": "lines", "id": "roads" }),
            json!({ "type": "raster" }),
        ]);

        assert_eq!(keys, ["raster:0", "id:roads", "raster:1"]);
    }

    #[test]
    fn a_camera_key_left_out_does_not_move_the_camera() {
        let camera = json!({ "center": [0.0, 0.0], "zoom": 3.0, "pitch": 0.0, "bearing": 0.0 });
        let found = changes(&json!({}), &json!({ "zoom": 5.0 }), &camera);

        assert_eq!(found.camera, [Key::Zoom]);
    }
}
