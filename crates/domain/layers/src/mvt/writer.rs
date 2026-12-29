//! A Mapbox Vector Tile (MVT 2.1) written: a tile made from others (a source in another grid, `crate::vector_tiles::regrid`) becomes
//! bytes again, read like any tile by isard's one reader (`crate::mvt`), kept for its picks and restyled from them.
//! A layer is written feature after feature (`LayerWriter::feature`), its keys and values numbered as they come, then
//! added to the tile's bytes (`LayerWriter::finish`).

use super::{GeometryType, Value};
use std::collections::HashMap;

/// The field of a feature that holds a polygon's outline where its rings are not (`LayerWriter::polygon`), as lines'
/// commands: isard's own, past those of the specification (1 to 4: id, tags, type and geometry), which a reader that
/// does not know it skips
pub(super) const OUTLINE: u32 = 16;

/// A value as a layer's table of values tells two of them apart: a number by its bits
#[derive(PartialEq, Eq, Hash)]
enum ValueKey {
    String(String),
    Number(u64),
    Bool(bool),
}

/// One layer of a tile being written
#[derive(Default)]
pub struct LayerWriter {
    /// Its features' messages, each a field of the layer already
    features: Vec<u8>,
    /// Its keys' messages, in the order of their numbers
    keys: Vec<u8>,
    /// Its values' messages, in the order of their numbers
    values: Vec<u8>,
    key_numbers: HashMap<String, u32>,
    value_numbers: HashMap<ValueKey, u32>,
}

impl LayerWriter {
    /// Whether no feature was written
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.features.is_empty()
    }

    /// One feature more: its id if it has one, its geometry type, its properties and its point lists in tile units (a
    /// ring with or without its first point again at its end). A list too short for its type is left out (a line of one point, a
    /// ring of two)
    pub fn feature<'a>(
        &mut self,
        id: Option<u64>,
        kind: GeometryType,
        properties: impl Iterator<Item = (&'a str, Value<'a>)>,
        lists: &[Vec<[i32; 2]>],
    ) {
        self.write(id, kind, properties, lists, None);
    }

    /// `feature` for a polygon whose `rings` run along edges that are not its own (those of the tile it was cut to):
    /// `outline`, the lines to outline it by, none where all its edges are such
    pub fn polygon<'a>(
        &mut self,
        id: Option<u64>,
        properties: impl Iterator<Item = (&'a str, Value<'a>)>,
        rings: &[Vec<[i32; 2]>],
        outline: &[Vec<[i32; 2]>],
    ) {
        self.write(id, GeometryType::Polygon, properties, rings, Some(outline));
    }

    fn write<'a>(
        &mut self,
        id: Option<u64>,
        kind: GeometryType,
        properties: impl Iterator<Item = (&'a str, Value<'a>)>,
        lists: &[Vec<[i32; 2]>],
        outline: Option<&[Vec<[i32; 2]>]>,
    ) {
        let mut tags = Vec::new();

        for (key, value) in properties {
            varint(&mut tags, u64::from(self.key_number(key)));
            varint(&mut tags, u64::from(self.value_number(value)));
        }

        let mut feature = Vec::new();

        if let Some(id) = id {
            varint_field(&mut feature, 1, id);
        }
        bytes_field(&mut feature, 2, &tags);
        varint_field(&mut feature, 3, kind as u64);
        bytes_field(&mut feature, 4, &geometry_commands(kind, lists));
        if let Some(outline) = outline {
            let commands = geometry_commands(GeometryType::Line, outline);

            bytes_field(&mut feature, u64::from(OUTLINE), &commands);
        }
        bytes_field(&mut self.features, 2, &feature);
    }

    /// The layer added to `tile`'s bytes under `name`, `extent` units across
    pub fn finish(self, name: &str, extent: u32, tile: &mut Vec<u8>) {
        let mut layer = Vec::with_capacity(self.features.len() + self.keys.len() + self.values.len() + name.len() + 16);

        varint_field(&mut layer, 15, 2);
        bytes_field(&mut layer, 1, name.as_bytes());
        layer.extend(self.features);
        layer.extend(self.keys);
        layer.extend(self.values);
        varint_field(&mut layer, 5, u64::from(extent));
        bytes_field(tile, 3, &layer);
    }

    /// The number of `key` among the layer's keys, written the first time
    fn key_number(&mut self, key: &str) -> u32 {
        if let Some(&number) = self.key_numbers.get(key) {
            return number;
        }

        let number = self.key_numbers.len() as u32;

        bytes_field(&mut self.keys, 3, key.as_bytes());
        self.key_numbers.insert(key.to_owned(), number);

        number
    }

    /// The number of `value` among the layer's values, written the first time: a string, a double, a boolean
    fn value_number(&mut self, value: Value) -> u32 {
        let key = match value {
            Value::String(text) => ValueKey::String(text.to_owned()),
            Value::Number(number) => ValueKey::Number(number.to_bits()),
            Value::Bool(flag) => ValueKey::Bool(flag),
        };

        if let Some(&number) = self.value_numbers.get(&key) {
            return number;
        }

        let number = self.value_numbers.len() as u32;
        let mut message = Vec::new();

        match value {
            Value::String(text) => bytes_field(&mut message, 1, text.as_bytes()),
            Value::Number(double) => {
                varint(&mut message, 3 << 3 | 1);
                message.extend(double.to_le_bytes());
            }
            Value::Bool(flag) => varint_field(&mut message, 7, u64::from(flag)),
        }
        bytes_field(&mut self.values, 4, &message);
        self.value_numbers.insert(key, number);

        number
    }
}

/// A feature's geometry as MVT's commands, from the cursor (0, 0): points after one `MoveTo`, a line's `MoveTo` and
/// `LineTo`, a ring closed by `ClosePath`
fn geometry_commands(kind: GeometryType, lists: &[Vec<[i32; 2]>]) -> Vec<u8> {
    const MOVE_TO: u64 = 1;
    const LINE_TO: u64 = 2;
    const CLOSE_PATH: u64 = 7;

    let shortest = match kind {
        GeometryType::Polygon => 3,
        GeometryType::Line => 2,
        GeometryType::Point | GeometryType::Unknown => 1,
    };
    let mut out = Vec::new();
    let mut cursor = [0_i32; 2];
    let mut to = |out: &mut Vec<u8>, [x, y]: [i32; 2]| {
        varint(out, zigzag(x.wrapping_sub(cursor[0])));
        varint(out, zigzag(y.wrapping_sub(cursor[1])));
        cursor = [x, y];
    };

    for list in lists {
        // A ring's first point again at its end is what `ClosePath` says
        let list = match list.as_slice() {
            [first, between @ .., last] if kind == GeometryType::Polygon && first == last => &list[..=between.len()],
            whole => whole,
        };

        if list.len() < shortest {
            continue;
        }

        let (first, rest) = (list[0], &list[1..]);

        if kind == GeometryType::Point {
            varint(&mut out, (list.len() as u64) << 3 | MOVE_TO);
            to(&mut out, first);
        } else {
            varint(&mut out, 1 << 3 | MOVE_TO);
            to(&mut out, first);
            varint(&mut out, (rest.len() as u64) << 3 | LINE_TO);
        }
        for &point in rest {
            to(&mut out, point);
        }
        if kind == GeometryType::Polygon {
            varint(&mut out, 1 << 3 | CLOSE_PATH);
        }
    }

    out
}

/// A signed number as protobuf's `sint32` writes it: small in either direction
fn zigzag(n: i32) -> u64 {
    u64::from(((n << 1) ^ (n >> 31)) as u32)
}

fn varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn varint_field(out: &mut Vec<u8>, field: u64, value: u64) {
    varint(out, field << 3);
    varint(out, value);
}

fn bytes_field(out: &mut Vec<u8>, field: u64, bytes: &[u8]) {
    varint(out, field << 3 | 2);
    varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvt;

    #[test]
    fn a_tile_written_reads_back_the_same() {
        let mut layer = LayerWriter::default();
        let town = [("kind", Value::String("town")), ("people", Value::Number(1200.5))];
        let road = [("kind", Value::String("road")), ("paved", Value::Bool(true))];
        let ring = [[0, 0], [4096, 0], [4096, 4096], [0, 4096]];

        layer.feature(
            Some(7),
            GeometryType::Point,
            town.into_iter(),
            &[vec![[10, -20], [30, 40]]],
        );
        layer.feature(
            None,
            GeometryType::Line,
            road.into_iter(),
            &[vec![[-64, 2048], [4160, 2048]], vec![[5, 5]]],
        );
        layer.feature(
            None,
            GeometryType::Polygon,
            road.into_iter(),
            &[[&ring[..], &ring[..1]].concat()],
        );

        let mut tile = Vec::new();

        layer.finish("l", 4096, &mut tile);

        let layers = mvt::decode(&tile, |_| true).unwrap();
        let written = &layers[0];
        let features: Vec<_> = written.features().collect();

        assert_eq!((written.name.as_str(), written.extent, features.len()), ("l", 4096, 3));
        assert_eq!(features[0].id(), Some(7));
        assert_eq!(features[0].geometry_type(), GeometryType::Point);
        assert_eq!(features[0].properties().collect::<Vec<_>>(), town);
        assert_eq!(features[1].properties().collect::<Vec<_>>(), road);
        // The line of one point left out; the key and the value both features share written once
        assert_eq!(
            features[1].geometry().collect::<Vec<_>>(),
            [&[[-64, 2048], [4160, 2048]][..]]
        );
        assert_eq!(
            (written.keys().count(), features[2].tags()[0]),
            (3, features[1].tags()[0])
        );
        assert_eq!(features[2].geometry().next().unwrap(), [&ring[..], &ring[..1]].concat());
        assert!(features.iter().all(|feature| feature.outline().is_none()));
    }

    #[test]
    fn a_polygon_s_outline_written_apart_reads_back_beside_its_rings() {
        let ring = vec![[0, 0], [100, 0], [100, 100], [0, 100]];
        let outlines = [
            vec![],
            vec![vec![[0, 0], [100, 0]], vec![[100, 100], [0, 100], [0, 50]]],
        ];
        let mut layer = LayerWriter::default();
        let mut tile = Vec::new();

        layer.feature(
            None,
            GeometryType::Polygon,
            std::iter::empty(),
            std::slice::from_ref(&ring),
        );
        for outline in &outlines {
            layer.polygon(None, std::iter::empty(), std::slice::from_ref(&ring), outline);
        }
        layer.finish("l", 4096, &mut tile);

        let layers = mvt::decode(&tile, |_| true).unwrap();
        let read: Vec<Option<Vec<Vec<[i32; 2]>>>> = layers[0]
            .features()
            .map(|feature| {
                assert_eq!(feature.geometry().next().unwrap()[..4], ring[..]);

                feature.outline().map(|lines| lines.map(<[_]>::to_vec).collect())
            })
            .collect();
        let [none, two] = outlines;

        assert_eq!(read, [None, Some(none), Some(two)]);
    }
}
