//! The properties of a tile's features, one row per feature: a property table of `EXT_structural_metadata` (3D Tiles
//! 1.1: scalars, booleans, strings and enums, read from their buffer views), or the JSON of a b3dm batch table (3D
//! Tiles 1.0, its properties given as arrays). Vectors, matrices, arrays and the batch table's binary body are left
//! out (null): what a feature's attributes are shown with. Plain values, not JSON: the engine hands them to
//! JavaScript as objects.

use super::gltf::{Gltf, index};
use serde_json::Value;

/// Features of a table at most: past it, the properties are left out
const MAX_FEATURES: usize = 1 << 20;

/// Values of a batch table at most (its properties times its features): the properties past it are left out (a few
/// empty arrays of a large `BATCH_LENGTH` made gigabytes of nulls)
const MAX_BATCH_VALUES: usize = 1 << 23;

/// A property's value for a feature
#[derive(Clone, Debug, PartialEq)]
pub enum Property {
    /// No value: its no-data value, a type left out (vector, matrix, array), or past the end of its buffer
    Null,
    /// A `BOOLEAN` property, or a JSON boolean of a batch table
    Bool(bool),
    /// Any scalar component type (integers widened to f64, f32 rounded to 7 significant digits)
    Number(f64),
    /// A `STRING` property, an `ENUM` property's name, or a JSON string of a batch table
    Text(String),
}

/// The properties of a tile's features: their names, and each feature's values in that order
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Properties {
    /// Property names, in the order of each feature's values
    pub names: Vec<String>,
    /// One row per feature (indexed by its feature ID), one value per name
    pub features: Vec<Vec<Property>>,
}

/// The properties of property table `table` of the glTF's `EXT_structural_metadata`, None if there is none
pub(super) fn property_table(gltf: &Gltf, table: usize) -> Result<Option<Properties>, String> {
    let metadata = &gltf.json["extensions"]["EXT_structural_metadata"];
    let table = &metadata["propertyTables"][table];
    let schema = &metadata["schema"];
    let Some(class) = table["class"].as_str().map(|c| &schema["classes"][c]) else {
        return Ok(None);
    };
    let Some(count) = index(&table["count"]).filter(|&c| c > 0 && c <= MAX_FEATURES) else {
        return Ok(None);
    };

    let mut out = Properties {
        names: Vec::new(),
        features: vec![Vec::new(); count],
    };

    for (name, property) in table["properties"].as_object().into_iter().flatten() {
        let definition = &class["properties"][name];

        // Each property's values from the tile's budget (many properties of many features are as many values): past
        // it, the properties left out, the tile kept
        if gltf.spend(count).is_err() {
            break;
        }

        let values = column(gltf, schema, definition, property, count)?;

        out.names.push(name.clone());

        for (feature, value) in out.features.iter_mut().zip(values) {
            feature.push(value);
        }
    }

    Ok(Some(out))
}

/// The values of one property for the `count` features, null where it has none (its no-data value)
fn column(
    gltf: &Gltf,
    schema: &Value,
    definition: &Value,
    property: &Value,
    count: usize,
) -> Result<Vec<Property>, String> {
    let nulls = || vec![Property::Null; count];

    if definition["array"].as_bool() == Some(true) {
        return Ok(nulls());
    }

    let Some(view) = index(&property["values"]) else {
        return Ok(nulls());
    };
    let bytes = gltf.view(view)?;
    let no_data = &definition["noData"];
    let values = match definition["type"].as_str() {
        Some("SCALAR") => {
            let component = definition["componentType"].as_str().unwrap_or("FLOAT32");

            numbers(&bytes, component, count)
                .into_iter()
                .map(|v| v.filter(|&v| !same(v, no_data)))
                // Shown at the precision stored, once told from the no-data value
                .map(|v| v.map(|v| if component == "FLOAT32" { round_f32(v as f32) } else { v }))
                .map(|v| v.map_or(Property::Null, Property::Number))
                .collect()
        }
        Some("BOOLEAN") => (0..count)
            .map(|i| {
                bytes
                    .get(i / 8)
                    .map_or(Property::Null, |b| Property::Bool(b >> (i % 8) & 1 == 1))
            })
            .collect(),
        Some("STRING") => {
            let Some(offsets) = index(&property["stringOffsets"]) else {
                return Ok(nulls());
            };
            let offsets = gltf.view(offsets)?;
            let kind = property["stringOffsetType"].as_str().unwrap_or("UINT32");
            let offsets = numbers(&offsets, kind, count + 1);
            let at = |k: usize| offsets.get(k).copied().flatten().map(|n| n as usize);

            (0..count)
                .map(|i| match (at(i), at(i + 1)) {
                    (Some(a), Some(b)) if a <= b => bytes.get(a..b).map_or(Property::Null, |s| {
                        let text = String::from_utf8_lossy(s);

                        if no_data.as_str() == Some(&*text) {
                            Property::Null
                        } else {
                            Property::Text(text.into_owned())
                        }
                    }),
                    _ => Property::Null,
                })
                .collect()
        }
        Some("ENUM") => {
            let Some(name) = definition["enumType"].as_str() else {
                return Ok(nulls());
            };
            let kind = schema["enums"][name]["valueType"].as_str().unwrap_or("UINT16");
            let names = schema["enums"][name]["values"]
                .as_array()
                .map_or(&[][..], Vec::as_slice);

            numbers(&bytes, kind, count)
                .into_iter()
                .map(|v| {
                    names
                        .iter()
                        .find(|e| v.is_some() && e["value"].as_f64() == v)
                        .and_then(|e| e["name"].as_str())
                        .map_or(Property::Null, |n| Property::Text(n.into()))
                })
                .collect()
        }
        _ => nulls(),
    };

    Ok(values)
}

/// Whether a value is the no-data value of its property
fn same(v: f64, no_data: &Value) -> bool {
    // Equal, or the same once stored as f32 (the no-data value of a FLOAT32 property is written in f64)
    no_data
        .as_f64()
        .is_some_and(|n| v.to_bits() == n.to_bits() || (v as f32).to_bits() == (n as f32).to_bits())
}

/// An f32 to 7 significant digits (394.8, not 394.79998779296875)
fn round_f32(value: f32) -> f64 {
    let v = f64::from(value);

    if v == 0.0 || !v.is_finite() {
        return v;
    }

    let scale = 10f64.powi(6 - v.abs().log10().floor() as i32);

    (v * scale).round() / scale
}

/// `count` numbers of a component type read from little-endian bytes (None past the end, or not finite)
fn numbers(bytes: &[u8], component: &str, count: usize) -> Vec<Option<f64>> {
    let size = match component {
        "INT8" | "UINT8" => 1,
        "INT16" | "UINT16" => 2,
        "INT32" | "UINT32" | "FLOAT32" => 4,
        "INT64" | "UINT64" | "FLOAT64" => 8,
        _ => return vec![None; count],
    };

    (0..count)
        .map(|i| {
            let b = bytes.get(i * size..(i + 1) * size)?;
            let mut a = [0u8; 8];

            a[..size].copy_from_slice(b);

            let v = match component {
                "INT8" => f64::from(i8::from_le_bytes([a[0]])),
                "UINT8" => f64::from(a[0]),
                "INT16" => f64::from(i16::from_le_bytes([a[0], a[1]])),
                "UINT16" => f64::from(u16::from_le_bytes([a[0], a[1]])),
                "INT32" => f64::from(i32::from_le_bytes([a[0], a[1], a[2], a[3]])),
                "UINT32" => f64::from(u32::from_le_bytes([a[0], a[1], a[2], a[3]])),
                "INT64" => i64::from_le_bytes(a) as f64,
                "UINT64" => u64::from_le_bytes(a) as f64,
                "FLOAT32" => f64::from(f32::from_le_bytes([a[0], a[1], a[2], a[3]])),
                _ => f64::from_le_bytes(a),
            };

            v.is_finite().then_some(v)
        })
        .collect()
}

/// The properties of a b3dm batch table given as JSON arrays, one row per feature (`BATCH_LENGTH` of them), None
/// without any; empty arrays left out, and the properties past `MAX_BATCH_VALUES` values
pub(super) fn batch_table(table: &Value, count: usize) -> Option<Properties> {
    let properties = table.as_object()?;

    if count == 0 || count > MAX_FEATURES {
        return None;
    }

    let mut out = Properties {
        names: Vec::new(),
        features: vec![Vec::new(); count],
    };

    for (name, values) in properties {
        // Binary properties (a byteOffset) and the hierarchy extension are left out
        let Some(values) = values.as_array().filter(|v| !v.is_empty()) else {
            continue;
        };

        if (out.names.len() + 1).saturating_mul(count) > MAX_BATCH_VALUES {
            break;
        }
        out.names.push(name.clone());

        for (k, feature) in out.features.iter_mut().enumerate() {
            feature.push(match values.get(k) {
                Some(Value::Bool(b)) => Property::Bool(*b),
                Some(Value::Number(n)) => n.as_f64().map_or(Property::Null, Property::Number),
                Some(Value::String(s)) => Property::Text(s.clone()),
                _ => Property::Null,
            });
        }
    }

    (!out.names.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests;
