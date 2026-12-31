//! The values of the page as the exports of a WebAssembly module read them, and the plain objects they give back:
//! one implementation for every module of `bindings/`.
//!
//! An export borrows its object while it runs (`&mut self`). A JavaScript function that throws under it
//! (`Array.from(undefined)`) runs no destructor: the borrow is never given back, and every later call of that object is
//! refused ("recursive use of an object"), a map's `render` included. The readers here answer an error instead, which
//! the export returns and wasm-bindgen throws once the borrow is over; clippy refuses the functions that throw
//! (`disallowed-methods` in `clippy.toml`).

use js_sys::{Array, Date, Float32Array, Float64Array, Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};

/// A plain object from key-value pairs
#[must_use]
pub fn object(entries: &[(&str, JsValue)]) -> JsValue {
    let out = Object::new();

    for (key, value) in entries {
        // Setting a property on a fresh plain object cannot fail
        let _ = Reflect::set(&out, &JsValue::from_str(key), value);
    }

    out.into()
}

/// A property of a page's value (undefined where it has none)
#[must_use]
pub fn get(value: &JsValue, key: &str) -> JsValue {
    if !value.is_object() {
        return JsValue::UNDEFINED;
    }

    Reflect::get(value, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

/// A number property of a page's value, None where it has none or another type
#[must_use]
pub fn number(value: &JsValue, key: &str) -> Option<f64> {
    get(value, key).as_f64()
}

/// A time given as a `Date`, as ms since 1970, or as text (what `JSON.stringify` writes of a `Date`); None for an invalid
/// `Date`, a text that is no date, or what is not a finite number
#[must_use]
pub fn milliseconds(value: &JsValue) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.dyn_ref::<Date>().map(Date::get_time))
        .or_else(|| value.as_string().map(|text| Date::parse(&text)))
        .filter(|time| time.is_finite())
}

/// A page's array, `name` it in the error
///
/// # Errors
///
/// `value` is not an array
pub fn list(value: &JsValue, name: &str) -> Result<Array, String> {
    if Array::is_array(value) {
        Ok(value.clone().unchecked_into())
    } else {
        Err(format!("{name}: an array expected"))
    }
}

/// `N` finite numbers of a page's array, `Float64Array` or `Float32Array` (a longitude and a latitude, a box), what
/// follows them left out
///
/// # Errors
///
/// `value` is not an array, or has not `N` finite numbers
pub fn numbers<const N: usize>(value: &JsValue, name: &str) -> Result<[f64; N], String> {
    let given: Vec<f64> = if let Some(array) = value.dyn_ref::<Float64Array>() {
        array.to_vec()
    } else if let Some(array) = value.dyn_ref::<Float32Array>() {
        array.to_vec().into_iter().map(f64::from).collect()
    } else {
        list(value, name)?.iter().map_while(|x| x.as_f64()).collect()
    };

    given
        .first_chunk::<N>()
        .filter(|numbers| numbers.iter().all(|x| x.is_finite()))
        .copied()
        .ok_or_else(|| format!("{name}: {N} numbers expected"))
}

/// The floats of a page's `Float32Array`, `Float64Array` or array of numbers, NaN for an item that is not one
///
/// # Errors
///
/// `value` is none of them
pub fn floats(value: &JsValue, name: &str) -> Result<Vec<f32>, String> {
    if let Some(array) = value.dyn_ref::<Float32Array>() {
        return Ok(array.to_vec());
    }
    if let Some(array) = value.dyn_ref::<Float64Array>() {
        return Ok(array.to_vec().into_iter().map(|x| x as f32).collect());
    }

    Ok(list(value, name)?
        .iter()
        .map(|x| x.as_f64().map_or(f32::NAN, |x| x as f32))
        .collect())
}
