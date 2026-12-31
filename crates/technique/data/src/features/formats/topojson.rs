//! A TopoJSON (its specification 1.0) topology's object read into columns: a `GeometryCollection` gives a feature per
//! member, another geometry one feature; its arcs stitched (each after the first without its first point, the last of
//! the one before; `~i` for arc i reversed) and dequantized by its transform, its ids and properties kept. A kind takes
//! what GeoJSON's reader takes (`geojson`). Positions in the topology's coordinates (longitudes and latitudes, as
//! TopoJSON's usually are).

use crate::bounds;
use crate::features::geometry::Position;
use crate::features::{Features, FeaturesWriter, Kind, PropertyValue};
use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::Value;
use std::cell::Cell;
use std::fmt;

/// The arcs of a topology, decoded once, and its transform
struct Topology {
    arcs: Vec<Vec<Position>>,
    /// Scale and translate of quantized positions; None when it is not quantized
    transform: Option<([f64; 2], [f64; 2])>,
    /// Positions the arcs may still be copied into: a small file may name a long arc any number of times
    left: Cell<usize>,
}

/// A JSON object's keys in the order it gives them (`serde_json`'s map sorts them), its values read past
struct Keys(Vec<String>);

impl<'de> Deserialize<'de> for Keys {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeysVisitor;

        impl<'de> Visitor<'de> for KeysVisitor {
            type Value = Keys;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Keys, A::Error> {
                let mut keys = Vec::new();

                while let Some(key) = map.next_key::<String>()? {
                    map.next_value::<IgnoredAny>()?;
                    keys.push(key);
                }

                Ok(Keys(keys))
            }
        }

        deserializer.deserialize_map(KeysVisitor)
    }
}

/// The name of a topology's first object, in the order the document gives them: the one read when none is named
fn first_object(bytes: &[u8]) -> Option<String> {
    struct Topology(Option<String>);

    impl<'de> Deserialize<'de> for Topology {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct TopologyVisitor;

            impl<'de> Visitor<'de> for TopologyVisitor {
                type Value = Topology;

                fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                    f.write_str("a TopoJSON topology")
                }

                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Topology, A::Error> {
                    let mut first = None;

                    while let Some(key) = map.next_key::<String>()? {
                        if key == "objects" {
                            first = map.next_value::<Keys>()?.0.into_iter().next();
                        } else {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }

                    Ok(Topology(first))
                }
            }

            deserializer.deserialize_map(TopologyVisitor)
        }
    }

    serde_json::from_slice::<Topology>(bytes).ok()?.0
}

/// The numbers of a JSON array
fn numbers(value: &Value) -> Option<Vec<f64>> {
    value.as_array()?.iter().map(Value::as_f64).collect()
}

/// A position of numbers, its third the height; NaN where it is cut short (an empty point, `[]`), which writes none
fn position(p: &[f64]) -> Position {
    (
        p.first().copied().unwrap_or(f64::NAN),
        p.get(1).copied().unwrap_or(f64::NAN),
        p.get(2).copied(),
    )
}

/// A JSON value as a feature's value: an object or an array as its JSON text, as GeoJSON's reader keeps it
fn property(value: &Value) -> PropertyValue {
    match value {
        Value::Null => PropertyValue::Null,
        Value::Bool(b) => PropertyValue::Bool(*b),
        Value::Number(n) => n.as_f64().map_or(PropertyValue::Null, PropertyValue::Number),
        Value::String(s) => PropertyValue::Text(s.clone()),
        other => PropertyValue::Text(other.to_string()),
    }
}

impl Topology {
    /// A position of the topology, dequantized when it is quantized
    fn at(&self, p: &[f64]) -> Position {
        let (x, y, z) = position(p);

        match self.transform {
            Some((scale, translate)) => (x * scale[0] + translate[0], y * scale[1] + translate[1], z),
            None => (x, y, z),
        }
    }

    /// A line of arcs: each after the first without its first point; an error past the positions left
    fn stitch(&self, indices: &Value) -> Result<Vec<Position>, String> {
        let mut out: Vec<Position> = Vec::new();

        for i in numbers(indices).unwrap_or_default() {
            let i = i as i64;
            let arc = self
                .arcs
                .get((if i < 0 { !i } else { i }) as usize)
                .map_or(&[][..], Vec::as_slice);
            let skip = usize::from(!out.is_empty());
            let left = self
                .left
                .get()
                .checked_sub(arc.len())
                .ok_or("a TopoJSON whose geometries repeat its arcs out of proportion")?;

            self.left.set(left);
            if i < 0 {
                out.extend(arc.iter().rev().skip(skip));
            } else {
                out.extend(arc.iter().skip(skip));
            }
        }

        Ok(out)
    }

    /// A geometry written into the current feature, a collection's members one by one
    fn write(&self, writer: &mut FeaturesWriter, g: &Value) -> Result<(), String> {
        let empty = Vec::new();
        let list = |key: &str| g.get(key).and_then(Value::as_array).unwrap_or(&empty);
        let geometry = &mut writer.geometry;

        match g.get("type").and_then(Value::as_str) {
            Some("Point") => {
                if let Some(p) = g.get("coordinates").and_then(numbers) {
                    geometry.write_point(self.at(&p));
                }
            }
            Some("MultiPoint") => {
                for p in list("coordinates").iter().filter_map(numbers) {
                    geometry.write_point(self.at(&p));
                }
            }
            Some("LineString") => geometry.write_line(&self.stitch(g.get("arcs").unwrap_or(&Value::Null))?),
            Some("MultiLineString") => {
                for arcs in list("arcs") {
                    geometry.write_line(&self.stitch(arcs)?);
                }
            }
            Some("Polygon") => {
                let rings = list("arcs")
                    .iter()
                    .map(|r| self.stitch(r))
                    .collect::<Result<Vec<_>, _>>()?;

                geometry.write_polygon(&rings);
            }
            Some("MultiPolygon") => {
                for polygon in list("arcs") {
                    let rings = polygon
                        .as_array()
                        .unwrap_or(&empty)
                        .iter()
                        .map(|r| self.stitch(r))
                        .collect::<Result<Vec<_>, _>>()?;

                    geometry.write_polygon(&rings);
                }
            }
            Some("GeometryCollection") => {
                for member in list("geometries") {
                    self.write(writer, member)?;
                }
            }
            _ => {}
        }

        Ok(())
    }

    /// A feature of a geometry: its properties, its id and its geometry
    fn feature(&self, writer: &mut FeaturesWriter, g: &Value) -> Result<(), String> {
        writer.feature();
        if let Some(properties) = g.get("properties").and_then(Value::as_object) {
            for (name, value) in properties {
                writer.set(name.clone(), property(value));
            }
        }
        if let Some(id) = g.get("id") {
            writer.set_id(property(id));
        }

        self.write(writer, g)
    }
}

/// Object `name` of a TopoJSON topology (default its first) in columns, its geometry read in one kind
///
/// # Errors
/// When the bytes are not JSON, the topology has no such object, or its geometries repeat its arcs out of proportion
/// (`bounds::inflation_limit`)
pub fn read(bytes: &[u8], name: Option<&str>, kind: Kind) -> Result<Features, String> {
    // A byte order mark ahead of the text ignored, as RFC 8259 allows
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let topology: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let objects = topology.get("objects").and_then(Value::as_object);
    let name = name.map(str::to_owned).or_else(|| first_object(bytes));
    let object = name
        .as_deref()
        .and_then(|name| objects.and_then(|o| o.get(name)))
        .ok_or_else(|| format!("no TopoJSON object {}", name.as_deref().unwrap_or_default()))?;
    let transform = topology.get("transform").map(|t| {
        let pair = |key: &str, default: f64| {
            let n = t.get(key).and_then(numbers).unwrap_or_default();

            [
                n.first().copied().unwrap_or(default),
                n.get(1).copied().unwrap_or(default),
            ]
        };

        (pair("scale", 1.0), pair("translate", 0.0))
    });
    // The arcs decoded once: delta-encoded when quantized
    let arcs = topology
        .get("arcs")
        .and_then(Value::as_array)
        .map(|arcs| {
            arcs.iter()
                .map(|arc| {
                    let (mut x, mut y) = (0.0, 0.0);

                    arc.as_array()
                        .map(|points| {
                            points
                                .iter()
                                .filter_map(numbers)
                                .map(|p| match transform {
                                    Some((scale, translate)) => {
                                        x += p.first().copied().unwrap_or(0.0);
                                        y += p.get(1).copied().unwrap_or(0.0);
                                        (
                                            x * scale[0] + translate[0],
                                            y * scale[1] + translate[1],
                                            p.get(2).copied(),
                                        )
                                    }
                                    None => position(&p),
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();
    let topology = Topology {
        arcs,
        transform,
        left: Cell::new(bounds::inflation_limit(bytes.len()) / size_of::<Position>()),
    };
    let mut writer = FeaturesWriter::new(kind);

    if object.get("type").and_then(Value::as_str) == Some("GeometryCollection") {
        for member in object.get("geometries").and_then(Value::as_array).into_iter().flatten() {
            topology.feature(&mut writer, member)?;
        }
    } else {
        topology.feature(&mut writer, object)?;
    }

    Ok(writer.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_point_is_a_feature_without_geometry() {
        let topology = br#"{"type":"Topology","arcs":[],"objects":{"a":{"type":"Point","coordinates":[]}}}"#;
        let geometry = read(topology, None, Kind::Points).unwrap().geometry;

        assert_eq!((geometry.offsets, geometry.positions), (vec![vec![0, 0]], vec![]));
    }

    #[test]
    fn an_arc_repeated_out_of_proportion_is_refused() {
        // One arc of 1000 points named by 10 000 lines: 10 million positions from 300 KB
        let arc = vec!["[1,2]"; 1000].join(",");
        let lines = vec![r#"{"type":"LineString","arcs":[0]}"#; 10_000].join(",");
        let topology = format!(
            r#"{{"type":"Topology","arcs":[[{arc}]],"objects":{{"a":{{"type":"GeometryCollection","geometries":[{lines}]}}}}}}"#
        );
        let error = read(topology.as_bytes(), None, Kind::Lines).unwrap_err();

        assert!(error.contains("repeat its arcs"), "{error}");
    }

    #[test]
    fn quantized_arcs_stitched_and_reversed() {
        let topology = br#"{"type":"Topology","transform":{"scale":[0.5,0.5],"translate":[10,20]},
          "arcs":[[[0,0],[2,0],[0,2]],[[2,2],[-2,0],[0,-2]]],
          "objects":{"a":{"type":"GeometryCollection","geometries":[
            {"type":"Polygon","arcs":[[0,1]],"id":7,"properties":{"name":"square"}},
            {"type":"LineString","arcs":[-2]}]}}}"#;
        let polygons = read(topology, None, Kind::Polygons).unwrap();

        assert_eq!(
            polygons.geometry.positions,
            [10.0, 20.0, 11.0, 20.0, 11.0, 21.0, 10.0, 21.0, 10.0, 20.0]
        );
        assert_eq!(
            polygons.ids,
            Some(vec![PropertyValue::Number(7.0), PropertyValue::Null])
        );

        let lines = read(topology, Some("a"), Kind::Lines).unwrap();

        assert_eq!(lines.geometry.offsets[0], [0, 1, 2]);
        assert_eq!(&lines.geometry.positions[10..], [10.0, 20.0, 10.0, 21.0, 11.0, 21.0]);
        assert!(read(topology, Some("b"), Kind::Lines).is_err());
    }
}
