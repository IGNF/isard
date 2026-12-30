//! GeoJSON (RFC 7946) read into columns: a `FeatureCollection`, a `Feature`, a bare geometry (a feature of its own)
//! or an array of features, read in one pass from its bytes, each geometry written into the layer's kind as it is met (no feature kept in between). What a kind
//! takes: points Point and MultiPoint; lines LineString, MultiLineString and the rings of Polygon and MultiPolygon;
//! polygons Polygon and MultiPolygon; the rest is left out, a GeometryCollection's members read one by one. The
//! positions stay in the data's CRS: the legacy `crs` member's name says which (`Features::crs`), none for longitudes
//! and latitudes.
//!
//! A property that is an object or an array is kept as its JSON text, as MapLibre keeps it (a GeoJSON source's nested
//! values come back as strings from `queryRenderedFeatures`): a feature's value is a `PropertyValue`, never a tree.

use crate::features::geometry::Kind;
use crate::features::{Features, FeaturesWriter, PropertyValue};
use serde::de::value::{MapAccessDeserializer, SeqAccessDeserializer};
use serde::de::{DeserializeSeed, Deserializer, Error as _, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::fmt;

/// Why GeoJSON cannot be read: `serde_json`'s error, with its line and column
pub type Error = serde_json::Error;

/// GeoJSON's bytes in columns, its geometry read in one kind
///
/// # Errors
/// When the bytes are not JSON, or not GeoJSON (an object without features, geometry nor coordinates), or a member is not of GeoJSON's type (coordinates that are not numbers)
pub fn read(bytes: &[u8], kind: Kind) -> Result<Features, Error> {
    let mut writer = FeaturesWriter::new(kind);
    // A byte order mark ahead of the text ignored, as RFC 8259 allows
    let mut json = serde_json::Deserializer::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes));

    Document(&mut writer).deserialize(&mut json)?;
    json.end()?;

    Ok(writer.finish())
}

/// The whole document: a collection, a feature, a geometry, or an array of features
struct Document<'r>(&'r mut FeaturesWriter);

impl<'de> DeserializeSeed<'de> for Document<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Document<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a GeoJSON FeatureCollection, Feature, geometry or array of features")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while seq.next_element_seed(Feature(self.0))?.is_some() {}

        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        // A feature's own members at the top, or a geometry's: the document is that feature
        let mut single = false;
        let mut geometry = GeometryMembers::default();
        // An `id` alone does not make a feature: a collection may have one, which is no feature's
        let mut id = None;
        // A collection may have a `properties` of its own too (RFC 7946, 6.1): no feature either
        let mut collection = false;
        // Something GeoJSON says of a document was met: not a server's `{ "error": … }`
        let mut geojson = false;

        while let Some(key) = map.next_key::<Key>()? {
            geojson |= !matches!(key, Key::Type | Key::Crs | Key::Id | Key::Other);
            match key {
                Key::Features => {
                    collection = true;
                    map.next_value_seed(FeatureList(self.0))?;
                }
                Key::Crs => self.0.crs = crs_name(&map.next_value::<Value>()?),
                Key::Id => id = Some(map.next_value_seed(Property)?),
                Key::Geometry | Key::Properties if collection => {
                    map.next_value::<IgnoredAny>()?;
                }
                Key::Geometry | Key::Properties => {
                    if !single {
                        single = true;
                        self.0.feature();
                    }
                    member(self.0, key, &mut map)?;
                }
                Key::Coordinates | Key::Geometries => {
                    if !single {
                        single = true;
                        self.0.feature();
                    }
                    geometry.read(self.0, key, &mut map)?;
                }
                Key::Type => collection |= geometry.read_type(self.0, &mut map)? == "FeatureCollection",
                Key::Other => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }

        if let (true, Some(id)) = (single, id) {
            self.0.set_id(id);
        }

        if geojson {
            Ok(())
        } else {
            Err(A::Error::custom(
                "not GeoJSON: an object without features, geometry nor coordinates",
            ))
        }
    }
}

/// The name in the legacy `crs` member (`{ "type": "name", "properties": { "name": "EPSG:2154" } }`)
fn crs_name(member: &Value) -> Option<String> {
    member.pointer("/properties/name")?.as_str().map(str::to_owned)
}

/// The members GeoJSON reads, any other skipped
#[derive(Clone, Copy)]
enum Key {
    Type,
    Features,
    Crs,
    Geometry,
    Properties,
    Id,
    Coordinates,
    Geometries,
    Other,
}

impl<'de> serde::Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeyVisitor;

        impl Visitor<'_> for KeyVisitor {
            type Value = Key;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a member's name")
            }

            fn visit_str<E: serde::de::Error>(self, key: &str) -> Result<Key, E> {
                Ok(match key {
                    "type" => Key::Type,
                    "features" => Key::Features,
                    "crs" => Key::Crs,
                    "geometry" => Key::Geometry,
                    "properties" => Key::Properties,
                    "id" => Key::Id,
                    "coordinates" => Key::Coordinates,
                    "geometries" => Key::Geometries,
                    _ => Key::Other,
                })
            }
        }

        deserializer.deserialize_identifier(KeyVisitor)
    }
}

/// A feature's member read into the columns
fn member<'de, A: MapAccess<'de>>(reader: &mut FeaturesWriter, key: Key, map: &mut A) -> Result<(), A::Error> {
    match key {
        Key::Geometry => map.next_value_seed(Geometry(reader)),
        Key::Properties => map.next_value_seed(Properties(reader)),
        Key::Id => {
            let id = map.next_value_seed(Property)?;

            reader.set_id(id);
            Ok(())
        }
        _ => map.next_value::<IgnoredAny>().map(drop),
    }
}

/// A collection's `features`
struct FeatureList<'r>(&'r mut FeaturesWriter);

impl<'de> DeserializeSeed<'de> for FeatureList<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for FeatureList<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an array of features")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while seq.next_element_seed(Feature(self.0))?.is_some() {}

        Ok(())
    }
}

/// A feature: its geometry, properties and id
struct Feature<'r>(&'r mut FeaturesWriter);

impl<'de> DeserializeSeed<'de> for Feature<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Feature<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a feature")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        self.0.feature();
        while let Some(key) = map.next_key::<Key>()? {
            member(self.0, key, &mut map)?;
        }

        Ok(())
    }
}

/// A feature's properties: each one a value of its column
struct Properties<'r>(&'r mut FeaturesWriter);

impl<'de> DeserializeSeed<'de> for Properties<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Properties<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a feature's properties")
    }

    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(name) = map.next_key::<String>()? {
            let value = map.next_value_seed(Property)?;

            self.0.set(name, value);
        }

        Ok(())
    }
}

/// A property's value (or a feature's id): an object or an array as its JSON text
struct Property;

impl<'de> DeserializeSeed<'de> for Property {
    type Value = PropertyValue;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<PropertyValue, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Property {
    type Value = PropertyValue;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a property's value")
    }

    fn visit_unit<E>(self) -> Result<PropertyValue, E> {
        Ok(PropertyValue::Null)
    }

    fn visit_bool<E>(self, v: bool) -> Result<PropertyValue, E> {
        Ok(PropertyValue::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<PropertyValue, E> {
        Ok(PropertyValue::Number(v as f64))
    }

    fn visit_u64<E>(self, v: u64) -> Result<PropertyValue, E> {
        Ok(PropertyValue::Number(v as f64))
    }

    fn visit_f64<E>(self, v: f64) -> Result<PropertyValue, E> {
        Ok(PropertyValue::Number(v))
    }

    fn visit_str<E>(self, v: &str) -> Result<PropertyValue, E> {
        Ok(PropertyValue::Text(v.to_owned()))
    }

    fn visit_string<E>(self, v: String) -> Result<PropertyValue, E> {
        Ok(PropertyValue::Text(v))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<PropertyValue, A::Error> {
        let value: Value = serde::Deserialize::deserialize(MapAccessDeserializer::new(map))?;

        Ok(PropertyValue::Text(value.to_string()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<PropertyValue, A::Error> {
        let value: Value = serde::Deserialize::deserialize(SeqAccessDeserializer::new(seq))?;

        Ok(PropertyValue::Text(value.to_string()))
    }
}

/// A geometry, written into the kind's columns: null for none
struct Geometry<'r>(&'r mut FeaturesWriter);

impl<'de> DeserializeSeed<'de> for Geometry<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Geometry<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a geometry or null")
    }

    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let mut members = GeometryMembers::default();

        while let Some(key) = map.next_key::<Key>()? {
            members.read(self.0, key, &mut map)?;
        }

        Ok(())
    }
}

/// A geometry's members, read in any order
#[derive(Default)]
struct GeometryMembers {
    /// Whether the type was met
    typed: bool,
    /// How the kind writes that type, None for one it leaves out
    shape: Option<Shape>,
    /// Coordinates met before the type: kept until it says how to read them
    early: Option<Value>,
}

impl GeometryMembers {
    /// The member `key`'s value, written into the current feature
    fn read<'de, A: MapAccess<'de>>(
        &mut self,
        reader: &mut FeaturesWriter,
        key: Key,
        map: &mut A,
    ) -> Result<(), A::Error> {
        match key {
            Key::Type => {
                self.read_type(reader, map)?;
            }
            Key::Coordinates if self.typed => map.next_value_seed(Coordinates {
                reader,
                shape: self.shape,
            })?,
            Key::Coordinates => self.early = Some(map.next_value()?),
            Key::Geometries => map.next_value_seed(Geometries(reader))?,
            _ => {
                map.next_value::<IgnoredAny>()?;
            }
        }

        Ok(())
    }

    /// The type, the next value: the coordinates met before it are written, now that it says how to read them
    fn read_type<'de, A: MapAccess<'de>>(
        &mut self,
        reader: &mut FeaturesWriter,
        map: &mut A,
    ) -> Result<String, A::Error> {
        let name: String = map.next_value()?;
        let known = Shape::of(reader.geometry.kind(), &name);

        if let Some(coordinates) = self.early.take() {
            coordinates_into(reader, known, coordinates).map_err(A::Error::custom)?;
        }
        (self.typed, self.shape) = (true, known);

        Ok(name)
    }
}

/// Coordinates read once the type is known
fn coordinates_into(reader: &mut FeaturesWriter, shape: Option<Shape>, coordinates: Value) -> Result<(), Error> {
    Coordinates { reader, shape }.deserialize(coordinates)
}

/// A GeometryCollection's members
struct Geometries<'r>(&'r mut FeaturesWriter);

impl<'de> DeserializeSeed<'de> for Geometries<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Geometries<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an array of geometries")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while seq.next_element_seed(Geometry(self.0))?.is_some() {}

        Ok(())
    }
}

/// What starts at an array's element as a kind reads it
#[derive(Clone, Copy)]
enum Start {
    /// Nothing: the element only holds what follows
    Nothing,
    /// A line, or a polygon's ring
    Part,
    /// A polygon
    Polygon,
}

/// How a geometry's coordinates are written in a kind: what starts with them, then what starts at each element of each
/// array above their positions' array; a point is a position alone
#[derive(Clone, Copy)]
struct Shape {
    point: bool,
    first: Start,
    levels: &'static [Start],
}

impl Shape {
    /// How a geometry type is written in a kind; None for one the kind leaves out
    fn of(kind: Kind, name: &str) -> Option<Self> {
        let shape = |first, levels| {
            Some(Self {
                point: false,
                first,
                levels,
            })
        };

        match (kind, name) {
            (Kind::Points, "Point") => Some(Self {
                point: true,
                first: Start::Nothing,
                levels: &[],
            }),
            (Kind::Points, "MultiPoint") => shape(Start::Nothing, &[]),
            (Kind::Lines, "LineString") => shape(Start::Part, &[]),
            (Kind::Lines, "MultiLineString" | "Polygon") => shape(Start::Nothing, &[Start::Part]),
            (Kind::Lines, "MultiPolygon") => shape(Start::Nothing, &[Start::Nothing, Start::Part]),
            (Kind::Polygons, "Polygon") => shape(Start::Polygon, &[Start::Part]),
            (Kind::Polygons, "MultiPolygon") => shape(Start::Nothing, &[Start::Polygon, Start::Part]),
            _ => None,
        }
    }
}

fn start(reader: &mut FeaturesWriter, what: Start) {
    match what {
        Start::Nothing => {}
        Start::Part => reader.geometry.part(),
        Start::Polygon => reader.geometry.polygon(),
    }
}

/// A geometry's `coordinates`, skipped for a type its kind leaves out
struct Coordinates<'r> {
    reader: &'r mut FeaturesWriter,
    shape: Option<Shape>,
}

impl<'de> DeserializeSeed<'de> for Coordinates<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        let Some(shape) = self.shape else {
            return deserializer.deserialize_ignored_any(IgnoredAny).map(drop);
        };

        if shape.point {
            return Position(self.reader).deserialize(deserializer);
        }
        start(self.reader, shape.first);
        Arrays {
            reader: self.reader,
            levels: shape.levels,
        }
        .deserialize(deserializer)
    }
}

/// An array above the positions: each element started (`levels[0]`), then read one level down; the positions' array
/// when no level is left
struct Arrays<'r> {
    reader: &'r mut FeaturesWriter,
    levels: &'static [Start],
}

impl<'de> DeserializeSeed<'de> for Arrays<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Arrays<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an array of coordinates")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        match self.levels.split_first() {
            None => while seq.next_element_seed(Position(&mut *self.reader))?.is_some() {},
            Some((&first, levels)) => {
                while seq
                    .next_element_seed(Element {
                        reader: &mut *self.reader,
                        first,
                        levels,
                    })?
                    .is_some()
                {}
            }
        }

        Ok(())
    }
}

/// An element of an array above the positions: what it starts, then its own arrays
struct Element<'r> {
    reader: &'r mut FeaturesWriter,
    first: Start,
    levels: &'static [Start],
}

impl<'de> DeserializeSeed<'de> for Element<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        start(self.reader, self.first);
        Arrays {
            reader: self.reader,
            levels: self.levels,
        }
        .deserialize(deserializer)
    }
}

/// A position: x, y and a third coordinate if it has one (a null one counts, as 0), the rest skipped
struct Position<'r>(&'r mut FeaturesWriter);

impl<'de> DeserializeSeed<'de> for Position<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Position<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a position")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let mut number = || seq.next_element::<Option<f64>>();
        let x = number()?.flatten().unwrap_or(f64::NAN);
        let y = number()?.flatten().unwrap_or(f64::NAN);
        let z = number()?.map(|z| z.unwrap_or(f64::NAN));

        while seq.next_element::<IgnoredAny>()?.is_some() {}
        self.0.geometry.position(x, y, z);

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PropertyValue::{Null, Number, Text};

    #[test]
    fn a_collection_in_each_kind() {
        let json = br#"{"type":"FeatureCollection","crs":{"type":"name","properties":{"name":"EPSG:2154"}},
          "features":[
            {"type":"Feature","id":7,"properties":{"name":"a","n":1,"nested":{"k":[1,2]}},
             "geometry":{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,0]],[[0.2,0.2],[0.4,0.2],[0.4,0.4],[0.2,0.2]]]}},
            {"type":"Feature","properties":null,"geometry":null},
            {"type":"Feature","properties":{"n":3},
             "geometry":{"coordinates":[[1,2,5],[3,4]],"type":"LineString"}},
            {"type":"Feature","geometry":{"type":"GeometryCollection","geometries":[
              {"type":"Point","coordinates":[9,9]},{"type":"MultiPoint","coordinates":[[8,8],[7,7]]}]}}
          ]}"#;
        let polygons = read(json, Kind::Polygons).unwrap();
        let lines = read(json, Kind::Lines).unwrap();
        let points = read(json, Kind::Points).unwrap();

        assert_eq!(polygons.crs.as_deref(), Some("EPSG:2154"));
        assert_eq!(
            polygons.geometry.offsets,
            [vec![0, 1, 1, 1, 1], vec![0, 2], vec![0, 4, 8]]
        );
        assert_eq!(polygons.geometry.heights, None);
        assert_eq!(lines.geometry.offsets, [vec![0, 2, 2, 3, 3], vec![0, 4, 8, 10]]);
        assert_eq!(&lines.geometry.positions[16..], [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(
            lines.geometry.heights.as_deref().map(|h| &h[8..]),
            Some(&[5.0, 0.0][..])
        );
        assert_eq!(points.geometry.offsets, [vec![0, 0, 0, 0, 3]]);
        assert_eq!(points.geometry.positions, [9.0, 9.0, 8.0, 8.0, 7.0, 7.0]);

        let attributes = &polygons.attributes;

        assert_eq!(attributes.names, ["name", "n", "nested"]);
        assert_eq!(attributes.value("n", 2), Number(3.0));
        assert_eq!(attributes.value("name", 2), Null);
        assert_eq!(attributes.value("nested", 0), Text(r#"{"k":[1,2]}"#.into()));
        assert_eq!(polygons.ids, Some(vec![Number(7.0), Null, Null, Null]));
    }

    #[test]
    fn a_feature_alone_and_an_array_of_features() {
        let feature = br#"{"type":"Feature","geometry":{"type":"Point","coordinates":[1,2]},"properties":{}}"#;
        let array = br#"[{"type":"Feature","geometry":{"type":"Point","coordinates":[1,2]}},
                         {"type":"Feature","geometry":{"type":"Point","coordinates":[3,4]}}]"#;

        assert_eq!(read(feature, Kind::Points).unwrap().geometry.features(), 1);
        assert_eq!(read(array, Kind::Points).unwrap().geometry.offsets, [vec![0, 1, 2]]);
        assert_eq!(read(array, Kind::Points).unwrap().ids, None);
    }

    #[test]
    fn a_bare_geometry_is_a_feature() {
        // RFC 7946, 1.4 and 3: a geometry is a GeoJSON text of its own, its members in any order
        for json in [
            r#"{"type":"Point","coordinates":[2,48]}"#,
            r#"{"coordinates":[2,48],"type":"Point"}"#,
            r#"{"type":"GeometryCollection","geometries":[{"type":"Point","coordinates":[2,48]}]}"#,
        ] {
            let geometry = read(json.as_bytes(), Kind::Points).unwrap().geometry;

            assert_eq!(
                (geometry.offsets, geometry.positions),
                (vec![vec![0, 1]], vec![2.0, 48.0]),
                "{json}"
            );
        }
    }

    #[test]
    fn a_collection_s_own_properties_are_no_feature() {
        let feature = r#"{"type":"Feature","geometry":{"type":"Point","coordinates":[2,48]},"properties":{}}"#;

        for json in [
            format!(r#"{{"type":"FeatureCollection","properties":{{"a":1}},"features":[{feature}]}}"#),
            format!(r#"{{"features":[{feature}],"properties":{{"a":1}},"type":"FeatureCollection"}}"#),
        ] {
            let read = read(json.as_bytes(), Kind::Points).unwrap();

            assert_eq!(read.geometry.offsets, [[0, 1]], "{json}");
        }
    }

    #[test]
    fn a_point_without_coordinates_is_a_feature_without_geometry() {
        let json = br#"{"type":"Feature","geometry":{"type":"Point","coordinates":[]},"properties":{}}"#;
        let geometry = read(json, Kind::Points).unwrap().geometry;

        assert_eq!((geometry.offsets, geometry.positions), (vec![vec![0, 0]], vec![]));
    }

    #[test]
    fn what_is_not_geojson_is_an_error() {
        assert!(read(br#"{"error":"no such layer"}"#, Kind::Points).is_err());
        assert!(read(br#"{"features":[]}"#, Kind::Points).is_ok());
        assert!(read(b"{", Kind::Points).is_err());
        assert!(
            read(
                br#"{"features":[{"geometry":{"type":"Point","coordinates":["x",1]}}]}"#,
                Kind::Points
            )
            .is_err()
        );
    }
}
