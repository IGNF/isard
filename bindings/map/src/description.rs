//! What changes from one description of the map to the next (`isard_map::map::description`) for the SDK's
//! `map.setSpec` (`map/description-state.ts` applies it). The descriptions are read where they are, the page's own
//! objects: nothing is copied nor written as JSON, and the module carries no JSON reader.

use crate::map::object;
use isard_map::map::description::{Changes, Key, Shape, Value, changes};
use js_sys::{Array, Number, Object, Reflect};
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
    /// For each layer of the next description, whether its description is the previous one's, its `data` left to the
    /// page
    #[api(ts = "boolean[]")]
    same: Vec<bool>,
    /// The indices of the previous layers that are no longer there
    #[api(ts = "number[]")]
    removed: Vec<i32>,
}

/// What changes from the description `previous` to `next`, the camera standing at `camera` (its `center`, `zoom`,
/// `pitch`, `bearing`). A layer is the previous one of the same `id`, else of its type at the same place among those
/// of its type; its `data` is not compared here (the page compares it)
#[cfg_attr(isard_api, api(function, module = "map", returns = "DescriptionChanges"))]
#[wasm_bindgen(js_name = descriptionChanges)]
#[must_use]
pub fn description_changes(
    #[cfg_attr(isard_api, api(ts = "object"))] previous: &JsValue,
    #[cfg_attr(isard_api, api(ts = "object"))] next: &JsValue,
    #[cfg_attr(isard_api, api(ts = "object"))] camera: &JsValue,
) -> Object {
    let found = changes(&Page(previous.clone()), &Page(next.clone()), &Page(camera.clone()));

    written(&found)
}

/// A value of the page's description
struct Page(JsValue);

impl Value for Page {
    fn field(&self, name: &str) -> Option<Self> {
        // Each call into the page costs (~50 ns): not an object, `Reflect.get` throws and the field is none, without a
        // call to ask first
        let value = Reflect::get(&self.0, &JsValue::from_str(name)).ok()?;

        (!value.is_undefined()).then_some(Self(value))
    }

    fn shape(&self) -> Shape<Self> {
        // A number, a text or a boolean told apart with one call
        if !self.0.is_object() {
            return Shape::Other;
        }
        if Array::is_array(&self.0) {
            return Shape::List(self.0.unchecked_ref::<Array>().iter().map(Self).collect());
        }
        if !plain(&self.0) {
            return Shape::Other;
        }

        // Its names and its values in two lists, not a list for each field (`Object.entries`)
        let object: &Object = self.0.unchecked_ref();
        let fields = Object::keys(object)
            .iter()
            .zip(Object::values(object).iter())
            .filter(|(_, value)| !value.is_undefined())
            .map(|(name, value)| (name.as_string().unwrap_or_default(), Self(value)))
            .collect();

        Shape::Object(fields)
    }

    fn identical(&self, other: &Self) -> bool {
        Object::is(&self.0, &other.0)
    }

    fn text(&self) -> Option<String> {
        // A number written by JavaScript: as the SDK writes it, and without Rust's formatting of floats in the module
        let number = || {
            self.0
                .dyn_ref::<Number>()?
                .to_string_with_radix(10)
                .ok()
                .map(String::from)
        };

        self.0.as_string().or_else(number)
    }
}

thread_local! {
    /// `Object.prototype`, the prototype of the page's plain objects
    static OBJECT_PROTOTYPE: JsValue = Object::get_prototype_of(&Object::new()).into();
}

/// Whether an object is a plain object, as JSON writes one (not a list, typed arrays, a function nor a class's object):
/// the SDK's `isPlain`, its prototype this page's `Object.prototype` or none
fn plain(object: &JsValue) -> bool {
    let prototype = Object::get_prototype_of(object);

    OBJECT_PROTOTYPE.with(|plain| Object::is(&prototype, plain)) || prototype.is_null()
}

/// The changes as the SDK reads them (`DescriptionChanges`)
fn written(found: &Changes) -> Object {
    let names = |keys: &[Key]| keys.iter().map(|key| JsValue::from_str(key.name())).collect::<Array>();
    let previous = found
        .layers
        .iter()
        .map(|layer| JsValue::from(layer.previous.map_or(-1.0, |index| index as f64)))
        .collect::<Array>();
    let same = found
        .layers
        .iter()
        .map(|layer| JsValue::from(layer.same))
        .collect::<Array>();
    let removed = found
        .removed
        .iter()
        .map(|&index| JsValue::from(index as f64))
        .collect::<Array>();

    object(&[
        ("scene", names(&found.scene).into()),
        ("camera", names(&found.camera).into()),
        ("controls", found.controls.into()),
        ("previous", previous.into()),
        ("same", same.into()),
        ("removed", removed.into()),
    ])
}
