//! A map's description (the options of `GeoMap.create` that are data, what `map.toSpec` gives and `map.setSpec` takes)
//! and what changes from one description to the next: the scene's settings, the camera, the controls, each layer kept,
//! changed or new, the layers gone. The page applies the changes (`map/description-state.ts`); its JSON Schema is
//! made from the type the SDK is generated with from `Key`.
//!
//! A description is read through `Value`, whatever holds it: the page's own objects in the map module (nothing copied
//! nor written as JSON), JSON in the tests. Two values are the same as the SDK's `sameJson` says: equal numbers, texts
//! and booleans, lists and plain objects of the same values, anything else (a function, typed arrays, a class's
//! object) only when it is the very same object. A layer's `data` is left to the page: it can be large, and the page
//! compares it where it has it.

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

/// A value of a description, whatever holds it
pub trait Value: Sized {
    /// Field `name` of a plain object; none when the value is not one, or the field is left out or undefined
    fn field(&self, name: &str) -> Option<Self>;

    /// What the value is: a list, a plain object, or anything else
    fn shape(&self) -> Shape<Self>;

    /// Whether the two values are the very same: equal numbers, texts or booleans, both null, or the same object
    fn identical(&self, other: &Self) -> bool;

    /// The value as a text, when it is a text or a number (a number written as JavaScript writes it)
    fn text(&self) -> Option<String>;
}

/// What a value of a description is
pub enum Shape<V> {
    /// A list, its items in their order
    List(Vec<V>),
    /// A plain object, its fields (those undefined left out)
    Object(Vec<(String, V)>),
    /// A number, a text, a boolean, null, or an object that is not plain (a function, typed arrays)
    Other,
}

/// A layer of the next description: the previous layer it is, if any, and whether its description stayed the same
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LayerChange {
    /// Its index among the previous description's layers; none for a new layer
    pub previous: Option<usize>,
    /// Its description is the previous one's, its `data` left aside (the page compares it)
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
pub fn changes<V: Value>(previous: &V, next: &V, camera: &V) -> Changes {
    let scene = SCENE
        .into_iter()
        .filter(|key| !same_field(previous, next, key.name()))
        .collect();
    let camera = CAMERA
        .into_iter()
        .filter(|key| next.field(key.name()).is_some() && !same_field(next, camera, key.name()))
        .collect();
    // Left out, the controls are none
    let (previous_controls, next_controls) = (list(previous, Key::Controls), list(next, Key::Controls));
    let controls = previous_controls.len() != next_controls.len()
        || previous_controls.iter().zip(&next_controls).any(|(a, b)| !same(a, b));
    let previous_layers = list(previous, Key::Layers);
    let next_layers = list(next, Key::Layers);
    let mut previous_keys: Vec<Option<LayerKey>> = layer_keys(&previous_layers).into_iter().map(Some).collect();
    let layers = layer_keys(&next_layers)
        .into_iter()
        .zip(&next_layers)
        .map(|(key, layer)| {
            let found = previous_keys.iter().position(|known| known.as_ref() == Some(&key));

            match found {
                Some(index) => {
                    // Each previous layer is found once
                    previous_keys[index] = None;
                    LayerChange {
                        previous: Some(index),
                        same: same_layer(&previous_layers[index], layer),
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

/// Whether two values are the same: the very same, or lists and plain objects of the same values
fn same<V: Value>(a: &V, b: &V) -> bool {
    if a.identical(b) {
        return true;
    }
    match (a.shape(), b.shape()) {
        (Shape::List(a), Shape::List(b)) => a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| same(a, b)),
        (Shape::Object(a), Shape::Object(b)) => same_fields(&a, &b, None),
        _ => false,
    }
}

/// Whether field `name` is the same in `a` and in `b` (left out in both counts as the same)
fn same_field<V: Value>(a: &V, b: &V, name: &str) -> bool {
    match (a.field(name), b.field(name)) {
        (Some(a), Some(b)) => same(&a, &b),
        (None, None) => true,
        _ => false,
    }
}

/// Whether two layers' descriptions are the same, their `data` left aside
fn same_layer<V: Value>(a: &V, b: &V) -> bool {
    // The very same description (given back as `toSpec` gave it), its data too
    if a.identical(b) {
        return true;
    }
    match (a.shape(), b.shape()) {
        (Shape::Object(a), Shape::Object(b)) => same_fields(&a, &b, Some("data")),
        _ => same(a, b),
    }
}

/// Whether two plain objects have the same fields of the same values, field `left_out` aside
fn same_fields<V: Value>(a: &[(String, V)], b: &[(String, V)], left_out: Option<&str>) -> bool {
    let kept = |fields: &[(String, V)]| {
        fields
            .iter()
            .filter(|(name, _)| Some(name.as_str()) != left_out)
            .count()
    };

    kept(a) == kept(b)
        && a.iter()
            .filter(|(name, _)| Some(name.as_str()) != left_out)
            .all(|(name, value)| {
                b.iter()
                    .find(|(other, _)| other == name)
                    .is_some_and(|(_, other)| same(value, other))
            })
}

/// A list of a description (its layers, its controls); empty when left out
fn list<V: Value>(description: &V, key: Key) -> Vec<V> {
    match description.field(key.name()).map(|value| value.shape()) {
        Some(Shape::List(items)) => items,
        _ => Vec::new(),
    }
}

/// How a description finds a layer again: by its `id`, else by its type and its place among the layers of its type
#[derive(PartialEq, Eq)]
enum LayerKey {
    Id(String),
    Place(String, usize),
}

/// How a description finds each of its layers again
fn layer_keys<V: Value>(layers: &[V]) -> Vec<LayerKey> {
    let mut counts: Vec<(String, usize)> = Vec::new();

    layers
        .iter()
        .map(|layer| {
            if let Some(id) = layer.field("id") {
                return LayerKey::Id(id.text().unwrap_or_default());
            }

            let kind = layer.field("type").and_then(|kind| kind.text()).unwrap_or_default();
            let place = if let Some((_, count)) = counts.iter_mut().find(|(known, _)| *known == kind) {
                *count += 1;
                *count - 1
            } else {
                counts.push((kind.clone(), 1));
                0
            };

            LayerKey::Place(kind, place)
        })
        .collect()
}
