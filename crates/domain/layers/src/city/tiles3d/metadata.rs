//! The properties of a tile's features, one row per feature: a property table of `EXT_structural_metadata` (3D Tiles
//! 1.1: scalars, booleans, strings and enums, read from their buffer views), or the JSON of a b3dm batch table (3D
//! Tiles 1.0, its properties given as arrays). Vectors, matrices, arrays and the batch table's binary body are left
//! out (null): what a feature's attributes are shown with. Plain values (`isard_data::features::PropertyValue`), not
//! JSON: the engine hands them to JavaScript as objects.
//!
//! A property's values are those the file means (`EXT_structural_metadata`): its no-data value told on the value stored,
//! then its normalization, scale and offset applied, its default given where it has no value.

use isard_data::features::PropertyValue;
use isard_graphic_engine::formats::bytes::index;
use isard_graphic_engine::formats::gltf::Gltf;
use serde_json::Value;

/// Features of a table at most: past it, the properties are left out
const MAX_FEATURES: usize = 1 << 20;

/// Values of a tile's batch table, or of its tables put one after the other, at most (their properties times their
/// features): what is past it is left out (a few empty arrays of a large `BATCH_LENGTH` made gigabytes of nulls)
const MAX_TABLE_VALUES: usize = 1 << 23;

/// The largest integer every integer up to which an f64 tells apart (2^53)
const MAX_EXACT_INTEGER: u64 = 1 << 53;

/// The properties of a tile's features: their names, and each feature's values in that order
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Properties {
    /// Property names, in the order of each feature's values
    pub names: Vec<String>,
    /// One row per feature (indexed by its feature ID), one value per name
    pub features: Vec<Vec<PropertyValue>>,
}

impl Properties {
    /// The properties in bytes, for a task to hand over with its tile (`task`), `from_bytes` reading them back: the
    /// names, then each feature's values, a tag before each (null, false, true, a number, a text); lengths and numbers
    /// little-endian
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let text = |out: &mut Vec<u8>, text: &str| {
            out.extend_from_slice(&(text.len() as u32).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
        };

        out.extend_from_slice(&(self.names.len() as u32).to_le_bytes());
        for name in &self.names {
            text(&mut out, name);
        }
        out.extend_from_slice(&(self.features.len() as u32).to_le_bytes());
        for value in self.features.iter().flatten() {
            match value {
                PropertyValue::Null => out.push(0),
                PropertyValue::Bool(false) => out.push(1),
                PropertyValue::Bool(true) => out.push(2),
                PropertyValue::Number(number) => {
                    out.push(3);
                    out.extend_from_slice(&number.to_le_bytes());
                }
                PropertyValue::Text(value) => {
                    out.push(4);
                    text(&mut out, value);
                }
            }
        }

        out
    }

    /// The properties of `tables` one after the other (one tile's, a composite's tiles), each with its number of
    /// features: a name missing in one of them null there. None when none has any, or past `MAX_FEATURES` and
    /// `MAX_TABLE_VALUES`
    pub(super) fn joined(mut tables: Vec<(Option<Self>, usize)>) -> Option<Self> {
        if let [(only, _)] = tables.as_mut_slice() {
            return only.take();
        }
        if tables.iter().all(|(own, _)| own.is_none()) {
            return None;
        }

        // Every name, in the order they first come, and where each table's go among them
        let mut names: Vec<String> = Vec::new();
        let mut total = 0_usize;
        let placed: Vec<(Vec<usize>, Vec<Vec<PropertyValue>>, usize)> = tables
            .into_iter()
            .map(|(own, count)| {
                let own = own.unwrap_or_default();
                let places = own
                    .names
                    .into_iter()
                    .map(|name| {
                        names.iter().position(|known| *known == name).unwrap_or_else(|| {
                            names.push(name);

                            names.len() - 1
                        })
                    })
                    .collect();

                total = total.saturating_add(count);

                (places, own.features, count)
            })
            .collect();
        let width = names.len();

        if total > MAX_FEATURES || total.saturating_mul(width) > MAX_TABLE_VALUES {
            return None;
        }

        let mut features = Vec::with_capacity(total);

        for (places, rows, count) in placed {
            let end = features.len() + count;

            features.extend(rows.into_iter().take(count).map(|values| {
                let mut row = vec![PropertyValue::Null; width];

                for (&place, value) in places.iter().zip(values) {
                    row[place] = value;
                }

                row
            }));
            features.resize_with(end, || vec![PropertyValue::Null; width]);
        }

        Some(Self { names, features })
    }

    /// Properties read back from their bytes (`to_bytes`)
    ///
    /// # Errors
    ///
    /// Bytes cut short, a tag not known, or a text that is not UTF-8
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut read = PropertyBytes { bytes, at: 0 };
        let names = (0..read.count()?).map(|_| read.text()).collect::<Result<Vec<_>, _>>()?;
        let mut features = Vec::new();

        for _ in 0..read.count()? {
            let mut row = Vec::with_capacity(names.len());

            for _ in 0..names.len() {
                row.push(match read.take(1)?[0] {
                    0 => PropertyValue::Null,
                    1 => PropertyValue::Bool(false),
                    2 => PropertyValue::Bool(true),
                    3 => PropertyValue::Number(f64::from_le_bytes(read.array()?)),
                    4 => PropertyValue::Text(read.text()?),
                    tag => return Err(format!("a tile's property: tag {tag} not known")),
                });
            }
            features.push(row);
        }

        Ok(Self { names, features })
    }
}

/// Properties' bytes being read (`Properties::from_bytes`)
struct PropertyBytes<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> PropertyBytes<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let taken = self
            .at
            .checked_add(length)
            .and_then(|end| self.bytes.get(self.at..end))
            .ok_or("a tile's properties cut short")?;

        self.at += length;

        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let mut out = [0; N];

        out.copy_from_slice(self.take(N)?);

        Ok(out)
    }

    fn count(&mut self) -> Result<usize, String> {
        Ok(u32::from_le_bytes(self.array()?) as usize)
    }

    fn text(&mut self) -> Result<String, String> {
        let length = self.count()?;

        String::from_utf8(self.take(length)?.to_vec()).map_err(|e| format!("a tile's property: {e}"))
    }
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

    // The properties of the table, then those it leaves out that have a default
    let given = table["properties"].as_object();
    let left_out = class["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, definition)| {
            !definition["default"].is_null() && given.is_none_or(|given| !given.contains_key(*name))
        });
    let properties = given
        .into_iter()
        .flatten()
        .chain(left_out.map(|(name, _)| (name, &Value::Null)));

    for (name, property) in properties {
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

/// The values of one property for the `count` features: its default (null without) where it has none, the whole
/// property left out of the table (`property` null) or its no-data value stored. Integers as texts, all of them, as
/// soon as an f64 cannot hold one (identifiers of 64 bits)
fn column(
    gltf: &Gltf,
    schema: &Value,
    definition: &Value,
    property: &Value,
    count: usize,
) -> Result<Vec<PropertyValue>, String> {
    if definition["array"].as_bool() == Some(true) {
        return Ok(vec![PropertyValue::Null; count]);
    }

    let mut default = plain(&definition["default"]);
    let Some(view) = index(&property["values"]) else {
        return Ok(vec![default; count]);
    };
    let bytes = gltf.view(view)?;
    let no_data = &definition["noData"];
    let values: Vec<Option<PropertyValue>> = match definition["type"].as_str() {
        Some("SCALAR") => {
            let component = definition["componentType"].as_str().unwrap_or("FLOAT32");
            let transform = Transform::of(definition, property, component);

            let stored: Vec<Option<Stored>> = numbers(&bytes, component, count)
                .into_iter()
                .map(|stored| stored.filter(|stored| !stored.is(no_data)))
                .collect();

            // One type a column: a filter compares all of it with a text, or all of it with a number
            if transform.is_none() && stored.iter().flatten().any(|stored| stored.is_past_f64()) {
                if let PropertyValue::Number(_) = default {
                    default = PropertyValue::Text(definition["default"].to_string());
                }

                stored.into_iter().map(|stored| Some(stored?.as_text())).collect()
            } else {
                stored
                    .into_iter()
                    .map(|stored| Some(transform.apply(stored?)))
                    .collect()
            }
        }
        Some("BOOLEAN") => (0..count)
            .map(|i| bytes.get(i / 8).map(|b| PropertyValue::Bool(b >> (i % 8) & 1 == 1)))
            .collect(),
        Some("STRING") => {
            let Some(offsets) = index(&property["stringOffsets"]) else {
                return Ok(vec![default; count]);
            };
            let offsets = gltf.view(offsets)?;
            let kind = property["stringOffsetType"].as_str().unwrap_or("UINT32");
            let offsets = numbers(&offsets, kind, count + 1);
            let at = |k: usize| offsets.get(k).copied().flatten().map(|n| n.as_f64() as usize);

            (0..count)
                .map(|i| {
                    let text = String::from_utf8_lossy(bytes.get(at(i)?..at(i + 1)?)?);

                    (no_data.as_str() != Some(&*text)).then(|| PropertyValue::Text(text.into_owned()))
                })
                .collect()
        }
        Some("ENUM") => {
            let declared = &schema["enums"][definition["enumType"].as_str().unwrap_or_default()];
            let kind = declared["valueType"].as_str().unwrap_or("UINT16");
            let names = declared["values"].as_array().map_or(&[][..], Vec::as_slice);

            numbers(&bytes, kind, count)
                .into_iter()
                .map(|stored| {
                    let name = names.iter().find(|e| stored.is_some_and(|s| s.is(&e["value"])))?["name"].as_str()?;

                    // Its no-data value is a name too
                    (no_data.as_str() != Some(name)).then(|| PropertyValue::Text(name.to_owned()))
                })
                .collect()
        }
        _ => return Ok(vec![PropertyValue::Null; count]),
    };

    Ok(values
        .into_iter()
        .map(|value| value.unwrap_or_else(|| default.clone()))
        .collect())
}

/// A JSON value as a property's: null for an array or an object
fn plain(value: &Value) -> PropertyValue {
    match value {
        Value::Bool(b) => PropertyValue::Bool(*b),
        Value::Number(n) => n.as_f64().map_or(PropertyValue::Null, PropertyValue::Number),
        Value::String(s) => PropertyValue::Text(s.clone()),
        _ => PropertyValue::Null,
    }
}

/// From the values stored of a scalar property to those it means: `stored / largest · scale + offset`
struct Transform {
    /// The largest value of its component type, which stands for 1 in a normalized property; None in the others
    largest: Option<f64>,
    scale: Option<f64>,
    offset: Option<f64>,
}

impl Transform {
    /// Of a property of a class (`definition`), its scale and offset the table's own (`property`) where it gives them
    fn of(definition: &Value, property: &Value, component: &str) -> Self {
        let largest = match component {
            "INT8" => i128::from(i8::MAX),
            "UINT8" => i128::from(u8::MAX),
            "INT16" => i128::from(i16::MAX),
            "UINT16" => i128::from(u16::MAX),
            "INT32" => i128::from(i32::MAX),
            "UINT32" => i128::from(u32::MAX),
            "INT64" => i128::from(i64::MAX),
            _ => i128::from(u64::MAX),
        };
        let normalized = definition["normalized"].as_bool() == Some(true) && !component.starts_with("FLOAT");
        let given = |name: &str| property[name].as_f64().or(definition[name].as_f64());

        Self {
            largest: normalized.then_some(largest as f64),
            scale: given("scale"),
            offset: given("offset"),
        }
    }

    /// Whether the values are those stored
    const fn is_none(&self) -> bool {
        self.largest.is_none() && self.scale.is_none() && self.offset.is_none()
    }

    /// The value a stored one means. As stored where the property has no transform, an f32 at its own precision
    fn apply(&self, stored: Stored) -> PropertyValue {
        let value = match stored {
            Stored::Single(value) => round_f32(value),
            Stored::Integer(_) | Stored::Double(_) => stored.as_f64(),
        };
        // The lowest signed integer is just past -1: the format holds it at -1
        let value = self.largest.map_or(value, |largest| (value / largest).max(-1.0));

        PropertyValue::Number(value * self.scale.unwrap_or(1.0) + self.offset.unwrap_or(0.0))
    }
}

/// A number as a property's buffer stores it
#[derive(Clone, Copy)]
enum Stored {
    /// Of any integer component type, exact
    Integer(i128),
    Single(f32),
    Double(f64),
}

impl Stored {
    fn as_f64(self) -> f64 {
        match self {
            Self::Integer(value) => value as f64,
            Self::Single(value) => f64::from(value),
            Self::Double(value) => value,
        }
    }

    /// Whether it is an integer an f64 may not hold
    const fn is_past_f64(self) -> bool {
        matches!(self, Self::Integer(value) if value.unsigned_abs() > MAX_EXACT_INTEGER as u128)
    }

    /// Its digits
    fn as_text(self) -> PropertyValue {
        PropertyValue::Text(match self {
            Self::Integer(value) => value.to_string(),
            Self::Single(value) => value.to_string(),
            Self::Double(value) => value.to_string(),
        })
    }

    /// Whether it is the number a JSON document writes (a no-data value, an enum's value), at its own precision: one of
    /// an f32 is written with the digits of an f64
    #[expect(clippy::float_cmp, reason = "the very number written, not one near it")]
    fn is(self, written: &Value) -> bool {
        match self {
            Self::Integer(value) => match (written.as_i64(), written.as_u64()) {
                (Some(written), _) => value == i128::from(written),
                (_, Some(written)) => value == i128::from(written),
                // Written as `255.0`
                _ => written.as_f64().is_some_and(|written| value as f64 == written),
            },
            Self::Single(value) => written.as_f64().is_some_and(|written| value == written as f32),
            Self::Double(value) => written.as_f64().is_some_and(|written| value == written),
        }
    }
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
fn numbers(bytes: &[u8], component: &str, count: usize) -> Vec<Option<Stored>> {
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

            let stored = match component {
                "INT8" => Stored::Integer(i8::from_le_bytes([a[0]]).into()),
                "UINT8" => Stored::Integer(a[0].into()),
                "INT16" => Stored::Integer(i16::from_le_bytes([a[0], a[1]]).into()),
                "UINT16" => Stored::Integer(u16::from_le_bytes([a[0], a[1]]).into()),
                "INT32" => Stored::Integer(i32::from_le_bytes([a[0], a[1], a[2], a[3]]).into()),
                "UINT32" => Stored::Integer(u32::from_le_bytes([a[0], a[1], a[2], a[3]]).into()),
                "INT64" => Stored::Integer(i64::from_le_bytes(a).into()),
                "UINT64" => Stored::Integer(u64::from_le_bytes(a).into()),
                "FLOAT32" => Stored::Single(f32::from_le_bytes([a[0], a[1], a[2], a[3]])),
                _ => Stored::Double(f64::from_le_bytes(a)),
            };

            stored.as_f64().is_finite().then_some(stored)
        })
        .collect()
}

/// The properties of a b3dm batch table given as JSON arrays, one row per feature (`BATCH_LENGTH` of them), None
/// without any; empty arrays left out, and the properties past `MAX_TABLE_VALUES` values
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

        if (out.names.len() + 1).saturating_mul(count) > MAX_TABLE_VALUES {
            break;
        }
        out.names.push(name.clone());

        for (k, feature) in out.features.iter_mut().enumerate() {
            feature.push(values.get(k).map_or(PropertyValue::Null, plain));
        }
    }

    (!out.names.is_empty()).then_some(out)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::content::decode;
    use super::super::content::tests::{f32s, glb};
    use super::Properties;
    use glam::DMat4;
    use isard_data::features::PropertyValue::{self, Bool, Null, Number, Text};
    use serde_json::json;

    #[test]
    fn a_property_table_gives_each_feature_its_properties() {
        // A triangle of 3 vertices, features 0, 1, 1; two buildings: heights (the second has none), names, a flag
        let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]); // positions, 36 bytes

        bin.extend(f32s(&[0.0, 1.0, 1.0])); // feature IDs at 36, 12 bytes
        bin.extend(f32s(&[12.5, f32::MAX])); // heights at 48, 8 bytes
        bin.extend(b"abcdefg\0"); // names at 56: "abc", "defg"
        bin.extend([0u32, 3, 7].iter().flat_map(|v| v.to_le_bytes())); // their offsets at 64, 12 bytes
        bin.extend([0b10u8, 0, 0, 0]); // flags at 76: false, true

        let json = json!({
            "asset": {"version": "2.0"},
            "extensionsUsed": ["EXT_mesh_features", "EXT_structural_metadata"],
            "buffers": [{"byteLength": bin.len()}],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 12},
                {"buffer": 0, "byteOffset": 48, "byteLength": 8},
                {"buffer": 0, "byteOffset": 56, "byteLength": 8},
                {"buffer": 0, "byteOffset": 64, "byteLength": 12},
                {"buffer": 0, "byteOffset": 76, "byteLength": 1}
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "SCALAR"}
            ],
            "meshes": [{"primitives": [{
                "attributes": {"POSITION": 0, "_FEATURE_ID_0": 1},
                "extensions": {"EXT_mesh_features": {"featureIds": [{"attribute": 0, "featureCount": 2, "propertyTable": 0}]}}
            }]}],
            "nodes": [{"mesh": 0}],
            "extensions": {"EXT_structural_metadata": {
                "schema": {"classes": {"building": {"properties": {
                    "hauteur": {"type": "SCALAR", "componentType": "FLOAT32", "noData": 3.402_823_466_385_288_6e38},
                    "nom": {"type": "STRING"},
                    "leger": {"type": "BOOLEAN"}
                }}}},
                "propertyTables": [{"class": "building", "count": 2, "properties": {
                    "hauteur": {"values": 2},
                    "nom": {"values": 3, "stringOffsets": 4},
                    "leger": {"values": 5}
                }}]
            }}
        });
        let mesh = decode(&glb(&json, &bin), &DMat4::IDENTITY, false, &[], &[]).unwrap();

        assert_eq!(mesh.primitives[0].features.as_deref(), Some(&[0.0, 1.0, 1.0][..]));

        let properties = mesh.properties.unwrap();

        assert_eq!(properties.names, ["hauteur", "leger", "nom"]);
        assert_eq!(
            properties.features,
            [
                vec![Number(12.5), Bool(false), Text("abc".into())],
                vec![Null, Bool(true), Text("defg".into())]
            ]
        );
    }

    /// A glb whose property table has a single property, "value": its definition in the class, its values' bytes (those
    /// of `count` features) and what its table says of it beside them
    pub(in super::super) fn glb_of_a_property(
        definition: &serde_json::Value,
        (values, count): (&[u8], usize),
        in_table: &serde_json::Value,
    ) -> Vec<u8> {
        let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

        bin.extend(f32s(&[0.0, 1.0, 1.0]));
        bin.extend(values);

        let mut property = in_table.clone();

        if property.is_object() {
            property["values"] = json!(2);
        }

        let properties = if property.is_null() {
            json!({})
        } else {
            json!({"value": property})
        };
        let json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": bin.len()}],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 12},
                {"buffer": 0, "byteOffset": 48, "byteLength": values.len()}
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "SCALAR"}
            ],
            "meshes": [{"primitives": [{
                "attributes": {"POSITION": 0, "_FEATURE_ID_0": 1},
                "extensions": {"EXT_mesh_features": {"featureIds": [{"attribute": 0, "featureCount": count, "propertyTable": 0}]}}
            }]}],
            "nodes": [{"mesh": 0}],
            "extensions": {"EXT_structural_metadata": {
                "schema": {
                    "classes": {"thing": {"properties": {"value": definition}}},
                    "enums": {"use": {"values": [{"name": "Unknown", "value": 0}, {"name": "Home", "value": 1}]}}
                },
                "propertyTables": [{"class": "thing", "count": count, "properties": properties}]
            }}
        });

        glb(&json, &bin)
    }

    /// The values read of the single property of `glb_of_a_property`
    fn read(
        definition: &serde_json::Value,
        values: (&[u8], usize),
        in_table: &serde_json::Value,
    ) -> Vec<PropertyValue> {
        let bytes = glb_of_a_property(definition, values, in_table);
        let properties = decode(&bytes, &DMat4::IDENTITY, false, &[], &[])
            .unwrap()
            .properties
            .unwrap();

        properties.features.into_iter().flatten().collect()
    }

    #[test]
    fn a_property_is_scaled_and_moved_as_its_class_or_its_table_says() {
        let heights: Vec<u8> = [1234i16, -50].iter().flat_map(|v| v.to_le_bytes()).collect();
        let centimetres = json!({"type": "SCALAR", "componentType": "INT16", "scale": 0.01, "offset": 100});

        assert_eq!(
            read(&centimetres, (&heights, 2), &json!({})),
            [Number(112.34), Number(99.5)]
        );
        // The table's own scale and offset over the class's
        assert_eq!(
            read(&centimetres, (&heights, 2), &json!({"scale": 1, "offset": 0})),
            [Number(1234.0), Number(-50.0)]
        );
        // Normalized: 255 stands for 1 in a UINT8, 127 in an INT8 whose lowest is held at -1
        let share =
            |component: &str| json!({"type": "SCALAR", "componentType": component, "normalized": true, "scale": 100});

        assert_eq!(
            read(&share("UINT8"), (&[255, 51], 2), &json!({})),
            [Number(100.0), Number(20.0)]
        );
        assert_eq!(
            read(&share("INT8"), (&[127, 0x80], 2), &json!({})),
            [Number(100.0), Number(-100.0)]
        );
    }

    #[test]
    fn a_no_data_value_is_told_at_the_precision_it_is_stored_at() {
        let scalar = |component: &str, no_data: serde_json::Value| json!({"type": "SCALAR", "componentType": component, "noData": no_data});
        let u32s: Vec<u8> = [u32::MAX, u32::MAX - 1].iter().flat_map(|v| v.to_le_bytes()).collect();
        let i32s: Vec<u8> = [16_777_216i32, 16_777_217]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();

        assert_eq!(
            read(&scalar("UINT32", json!(4_294_967_295u32)), (&u32s, 2), &json!({})),
            [Null, Number(4_294_967_294.0)]
        );
        assert_eq!(
            read(&scalar("INT32", json!(16_777_216)), (&i32s, 2), &json!({})),
            [Null, Number(16_777_217.0)]
        );
        // Told on the value stored, before its scale
        let mut scaled = scalar("UINT8", json!(255));

        scaled["scale"] = json!(2);
        assert_eq!(read(&scaled, (&[255, 4], 2), &json!({})), [Null, Number(8.0)]);
    }

    #[test]
    fn an_identifier_of_64_bits_keeps_its_digits_and_makes_its_column_texts() {
        let ids = |ids: [u64; 3]| ids.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        let column = json!({"type": "SCALAR", "componentType": "UINT64", "noData": u64::MAX, "default": 7});

        assert_eq!(
            read(&column, (&ids([9_007_199_254_740_993, 42, u64::MAX]), 3), &json!({})),
            ["9007199254740993", "42", "7"].map(|digits| Text(digits.into()))
        );
        // Numbers as long as an f64 holds them all, whatever stands for no data
        assert_eq!(
            read(&column, (&ids([9_007_199_254_740_992, 42, u64::MAX]), 3), &json!({})),
            [Number(9_007_199_254_740_992.0), Number(42.0), Number(7.0)]
        );
    }

    #[test]
    fn tables_joined_have_every_name_null_where_a_table_lacks_it() {
        let table = |names: &[&str], features: Vec<Vec<PropertyValue>>| {
            Some(Properties {
                names: names.iter().map(|&name| name.to_owned()).collect(),
                features,
            })
        };
        let joined = Properties::joined(vec![
            (table(&["id"], vec![vec![Number(1.0)]]), 2),
            (None, 1),
            (table(&["use", "id"], vec![vec![Text("home".into()), Number(2.0)]]), 1),
        ])
        .expect("properties");

        assert_eq!(joined.names, ["id", "use"]);
        assert_eq!(
            joined.features,
            [
                vec![Number(1.0), Null],
                vec![Null, Null],
                vec![Null, Null],
                vec![Number(2.0), Text("home".into())]
            ]
        );
        assert_eq!(Properties::joined(vec![(None, 1), (None, 1)]), None);

        // Nine values for each of a million features, past `MAX_TABLE_VALUES`: none, whatever follows
        let wide = table(&["a", "b", "c", "d", "e", "f", "g", "h", "i"], Vec::new());

        assert_eq!(
            Properties::joined(vec![
                (wide, 1 << 19),
                (None, (1 << 19) - 1),
                (table(&["a"], Vec::new()), 1)
            ]),
            None
        );
    }

    #[test]
    fn an_enum_s_no_data_value_is_a_name() {
        let home = |no_data: &str| json!({"type": "ENUM", "enumType": "use", "noData": no_data});

        assert_eq!(
            read(&home("Unknown"), (&[0, 0, 1, 0], 2), &json!({})),
            [Null, Text("Home".into())]
        );
    }

    #[test]
    fn a_default_stands_where_a_property_has_no_value() {
        let floors = json!({"type": "SCALAR", "componentType": "UINT8", "noData": 0, "scale": 2, "default": 1});

        // In its final form: not scaled
        assert_eq!(read(&floors, (&[0, 3], 2), &json!({})), [Number(1.0), Number(6.0)]);
        // The property left out of the table
        assert_eq!(
            read(&floors, (&[], 2), &serde_json::Value::Null),
            [Number(1.0), Number(1.0)]
        );
    }

    #[test]
    fn a_batch_table_gives_its_arrays() {
        let table = json!({"id": ["a", "b"], "h": [3, 4], "binary": {"byteOffset": 0, "componentType": "FLOAT"}});
        let properties = super::batch_table(&table, 2).unwrap();

        assert_eq!(properties.names, ["h", "id"]);
        assert_eq!(
            properties.features,
            [vec![Number(3.0), Text("a".into())], vec![Number(4.0), Text("b".into())]]
        );
        assert_eq!(super::batch_table(&json!({}), 2), None);
        assert!((super::round_f32(394.8) - 394.8).abs() < 1e-12);

        // Empty arrays of a million features: none; past `MAX_TABLE_VALUES`, the properties left out
        let empty: serde_json::Map<String, serde_json::Value> =
            (0..200).map(|i| (format!("p{i}"), json!([]))).collect();

        assert_eq!(super::batch_table(&empty.into(), 1 << 20), None);

        let full: serde_json::Map<String, serde_json::Value> =
            (0..20).map(|i| (format!("p{i:02}"), json!([1]))).collect();
        let properties = super::batch_table(&full.into(), 1 << 20).unwrap();

        assert_eq!(properties.names.len(), super::MAX_TABLE_VALUES >> 20);
    }
}
