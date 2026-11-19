//! Mapbox Vector Tiles (MVT 2.1) read: layers of features with their properties and geometry, in tile units
//! (`extent`, usually 4096 across, y down). Points are lists of points, lines lists of lines, polygons lists of rings
//! unclosed (the outer ones clockwise in tile units, holes the other way round, as the specification says). Only the
//! layers asked for are read; a malformed tile is an error, never a panic.

use super::pbf::{Reader, Wire, packed, zigzag};

/// A feature's geometry type
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Not said
    Unknown,
    /// Points
    Point,
    /// Lines
    Line,
    /// Polygons
    Polygon,
}

/// A property's value
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A string
    String(String),
    /// A number (floats, doubles and integers alike)
    Number(f64),
    /// A boolean
    Bool(bool),
}

impl Value {
    /// Its number; None for a string or a boolean
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// Its string; None for a number or a boolean
    #[must_use]
    pub fn string(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }
}

/// A feature of a layer
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    /// Its id, if it has one
    pub id: Option<u64>,
    /// Its geometry type
    pub kind: Kind,
    /// Its properties: pairs of indices into its layer's keys and values (`Layer::property`)
    tags: Vec<u32>,
    /// Its point lists, in tile units
    pub geometry: Vec<Vec<[i32; 2]>>,
}

/// A layer of a tile
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// Its name
    pub name: String,
    /// Tile units across the tile
    pub extent: u32,
    /// Its features
    pub features: Vec<Feature>,
    keys: Vec<String>,
    values: Vec<Value>,
}

impl Layer {
    /// A feature's property by its key
    #[must_use]
    pub fn property<'a>(&'a self, feature: &'a Feature, key: &str) -> Option<&'a Value> {
        self.properties(feature).find(|&(k, _)| k == key).map(|(_, v)| v)
    }

    /// A feature's properties: its keys and values (none of a feature of another layer whose tags this one lacks)
    pub fn properties<'a>(&'a self, feature: &'a Feature) -> impl Iterator<Item = (&'a str, &'a Value)> {
        feature
            .tags
            .as_chunks::<2>()
            .0
            .iter()
            .filter_map(|&[k, v]| Some((self.keys.get(k as usize)?.as_str(), self.values.get(v as usize)?)))
    }
}

/// The layers of a tile whose names `wanted` takes, in the tile's order
///
/// # Errors
///
/// The tile is malformed: a field cut short, a property's index past its layer's keys or values, a geometry's command
/// past its coordinates
pub fn decode(bytes: &[u8], wanted: impl Fn(&str) -> bool) -> Result<Vec<Layer>, String> {
    let mut reader = Reader::new(bytes);
    let mut layers = Vec::new();

    while let Some((number, value)) = reader.field()? {
        if let (3, Wire::Bytes(layer)) = (number, value)
            && wanted(&layer_name(layer)?)
        {
            layers.push(read_layer(layer)?);
        }
    }

    Ok(layers)
}

/// A layer's name, read before the rest of it
fn layer_name(bytes: &[u8]) -> Result<String, String> {
    let mut reader = Reader::new(bytes);

    while let Some((number, value)) = reader.field()? {
        if let (1, Wire::Bytes(name)) = (number, value) {
            return Ok(String::from_utf8_lossy(name).into_owned());
        }
    }

    Ok(String::new())
}

fn read_layer(bytes: &[u8]) -> Result<Layer, String> {
    let mut reader = Reader::new(bytes);
    let mut layer = Layer {
        name: String::new(),
        extent: 4096,
        features: Vec::new(),
        keys: Vec::new(),
        values: Vec::new(),
    };

    while let Some((number, value)) = reader.field()? {
        match (number, value) {
            (1, Wire::Bytes(name)) => layer.name = String::from_utf8_lossy(name).into_owned(),
            (2, Wire::Bytes(feature)) => layer.features.push(read_feature(feature)?),
            (3, Wire::Bytes(key)) => layer.keys.push(String::from_utf8_lossy(key).into_owned()),
            (4, Wire::Bytes(value)) => layer.values.push(read_value(value)?),
            (5, Wire::Varint(extent)) => layer.extent = u32::try_from(extent).map_err(|_| "mvt: an extent past u32")?,
            _ => {}
        }
    }

    let (keys, values) = (layer.keys.len(), layer.values.len());
    let in_range = |f: &Feature| {
        f.tags.len().is_multiple_of(2)
            && f.tags
                .as_chunks::<2>()
                .0
                .iter()
                .all(|&[k, v]| (k as usize) < keys && (v as usize) < values)
    };

    if !layer.features.iter().all(in_range) {
        return Err(format!(
            "mvt: a property past the keys or values of layer {}",
            layer.name
        ));
    }

    Ok(layer)
}

fn read_feature(bytes: &[u8]) -> Result<Feature, String> {
    let mut reader = Reader::new(bytes);
    let mut feature = Feature {
        id: None,
        kind: Kind::Unknown,
        tags: Vec::new(),
        geometry: Vec::new(),
    };

    while let Some((number, value)) = reader.field()? {
        match (number, value) {
            (1, Wire::Varint(id)) => feature.id = Some(id),
            (2, Wire::Bytes(tags)) => {
                feature.tags = packed(tags)?
                    .into_iter()
                    .map(|t| u32::try_from(t).map_err(|_| "mvt: a tag past u32"))
                    .collect::<Result<_, _>>()?;
            }
            (3, Wire::Varint(kind)) => {
                feature.kind = match kind {
                    1 => Kind::Point,
                    2 => Kind::Line,
                    3 => Kind::Polygon,
                    _ => Kind::Unknown,
                };
            }
            (4, Wire::Bytes(geometry)) => feature.geometry = read_geometry(&packed(geometry)?)?,
            _ => {}
        }
    }

    Ok(feature)
}

fn read_value(bytes: &[u8]) -> Result<Value, String> {
    let mut reader = Reader::new(bytes);
    let mut value = Value::String(String::new());

    while let Some((number, wire)) = reader.field()? {
        value = match (number, wire) {
            (1, Wire::Bytes(s)) => Value::String(String::from_utf8_lossy(s).into_owned()),
            (2, Wire::Fixed32(b)) => Value::Number(f64::from(f32::from_le_bytes(b))),
            (3, Wire::Fixed64(b)) => Value::Number(f64::from_le_bytes(b)),
            // int64 in two's complement
            (4, Wire::Varint(v)) => Value::Number(v.cast_signed() as f64),
            (5, Wire::Varint(v)) => Value::Number(v as f64),
            (6, Wire::Varint(v)) => Value::Number(zigzag(v) as f64),
            (7, Wire::Varint(v)) => Value::Bool(v != 0),
            _ => continue,
        };
    }

    Ok(value)
}

/// A geometry's commands (`MoveTo` 1, `LineTo` 2, `ClosePath` 7) as point lists: each `MoveTo` starts one
fn read_geometry(commands: &[u64]) -> Result<Vec<Vec<[i32; 2]>>, String> {
    let mut parts: Vec<Vec<[i32; 2]>> = Vec::new();
    let mut cursor = [0i64; 2];
    let mut at = 0;

    while let Some(&command) = commands.get(at) {
        let (id, count) = (command & 7, (command >> 3) as usize);

        at += 1;
        match id {
            1 | 2 => {
                let end = count
                    .checked_mul(2)
                    .and_then(|n| n.checked_add(at))
                    .filter(|&end| end <= commands.len())
                    .ok_or("mvt: a geometry's command past its coordinates")?;

                for pair in commands[at..end].as_chunks::<2>().0 {
                    cursor[0] += zigzag(pair[0]);
                    cursor[1] += zigzag(pair[1]);

                    let point = cursor.map(|c| c.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);

                    if id == 1 || parts.is_empty() {
                        parts.push(Vec::new());
                    }
                    if let Some(part) = parts.last_mut() {
                        part.push(point);
                    }
                }
                at = end;
            }
            7 => {}
            _ => return Err(format!("mvt: geometry command {id}")),
        }
    }

    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A varint's bytes
    fn varint(mut v: u64) -> Vec<u8> {
        let mut out = Vec::new();

        loop {
            let byte = (v & 0x7f) as u8;

            v >>= 7;
            if v == 0 {
                out.push(byte);

                return out;
            }
            out.push(byte | 0x80);
        }
    }

    /// A length-delimited field
    fn bytes_field(number: u32, bytes: &[u8]) -> Vec<u8> {
        let mut out = varint(u64::from(number) << 3 | 2);

        out.extend(varint(bytes.len() as u64));
        out.extend(bytes);

        out
    }

    /// A varint field
    fn varint_field(number: u32, value: u64) -> Vec<u8> {
        let mut out = varint(u64::from(number) << 3);

        out.extend(varint(value));

        out
    }

    /// A packed field of varints
    fn packed_field(number: u32, values: &[u64]) -> Vec<u8> {
        bytes_field(number, &values.iter().flat_map(|&v| varint(v)).collect::<Vec<_>>())
    }

    /// A zigzag-encoded value
    fn zz(v: i64) -> u64 {
        ((v << 1) ^ (v >> 63)) as u64
    }

    /// A tile of two layers: "building", a square with a height, and "place", a point named
    fn tile() -> Vec<u8> {
        // A square from (10, 10), 20 across: MoveTo 1, LineTo 3, ClosePath
        let square = [9, zz(10), zz(10), 26, zz(20), 0, 0, zz(20), zz(-20), 0, 15];
        let building = [
            bytes_field(1, b"building"),
            bytes_field(
                2,
                &[
                    varint_field(1, 7),
                    packed_field(2, &[0, 0]),
                    varint_field(3, 3),
                    packed_field(4, &square),
                ]
                .concat(),
            ),
            bytes_field(3, b"render_height"),
            // A double
            bytes_field(4, &[vec![0x19], 12.5f64.to_le_bytes().to_vec()].concat()),
            varint_field(5, 4096),
        ]
        .concat();
        let place = [
            bytes_field(1, b"place"),
            bytes_field(
                2,
                &[
                    packed_field(2, &[0, 0]),
                    varint_field(3, 1),
                    packed_field(4, &[9, zz(100), zz(200)]),
                ]
                .concat(),
            ),
            bytes_field(3, b"name"),
            bytes_field(4, &bytes_field(1, b"Paris")),
        ]
        .concat();

        [bytes_field(3, &building), bytes_field(3, &place)].concat()
    }

    #[test]
    fn reads_layers_features_and_properties() {
        let layers = decode(&tile(), |_| true).expect("a tile");

        assert_eq!(layers.len(), 2);

        let building = &layers[0];
        let feature = &building.features[0];

        assert_eq!((building.name.as_str(), building.extent), ("building", 4096));
        assert_eq!((feature.id, feature.kind), (Some(7), Kind::Polygon));
        assert_eq!(feature.geometry, vec![vec![[10, 10], [30, 10], [30, 30], [10, 30]]]);
        assert_eq!(building.property(feature, "render_height"), Some(&Value::Number(12.5)));
        assert_eq!(building.property(feature, "colour"), None);

        let place = &layers[1];

        assert_eq!(place.features[0].geometry, vec![vec![[100, 200]]]);
        assert_eq!(
            place.property(&place.features[0], "name").and_then(Value::string),
            Some("Paris")
        );
    }

    #[test]
    fn reads_only_the_layers_asked_for() {
        let layers = decode(&tile(), |name| name == "place").expect("a tile");

        assert_eq!(layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["place"]);
    }

    #[test]
    fn a_malformed_tile_is_an_error() {
        // A property past the layer's keys
        let layer = [
            bytes_field(1, b"l"),
            bytes_field(2, &packed_field(2, &[3, 0])),
            bytes_field(3, b"k"),
            bytes_field(4, &bytes_field(1, b"v")),
        ]
        .concat();

        assert!(decode(&bytes_field(3, &layer), |_| true).is_err());

        // A LineTo of 5 points with 2 coordinates
        let feature = bytes_field(2, &packed_field(4, &[9, 0, 0, 42, 1, 1]));

        assert!(decode(&bytes_field(3, &[bytes_field(1, b"l"), feature].concat()), |_| true).is_err());

        // The tile cut short anywhere
        let whole = tile();

        for end in 1..whole.len() {
            let _ = decode(&whole[..end], |_| true);
        }
    }
}
