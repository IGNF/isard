//! A Mapbox Vector Tile (MVT 2.1) read into columns: per layer, its features' geometry types, ids, point lists and properties
//! in a few flat arrays rather than an object per feature. A city's tile holds some hundred thousand points in thirty
//! thousand lists: as columns they take a few allocations and can be handed to JavaScript as typed arrays.
//!
//! Coordinates are in tile units (`extent` across, usually 4096, y down). A point feature's points are lists of one
//! point, a line's lists its lines, a polygon's lists its rings, the outer ones clockwise in tile units and the holes
//! the other way round, as the specification says. A `ClosePath` repeats the ring's first point at its end, as
//! `@mapbox/vector-tile` reads it (the reference of the contract test, `tests/fixtures/mvt.json`).
//!
//! Only the layers asked for are read: the others are skipped after their name. A malformed tile is an error, never a
//! panic: a field cut short, a property past its layer's keys or values, a geometry's command past its coordinates.
//!
//! The one reader of isard: the SDK's workers through the vector tiles module (`isard_vector_tiles_bg.wasm`), the
//! native application and the `LiDAR` HD index alike. A tile made from others is written by `writer`.

pub mod writer;

use isard_graphic_engine::formats::protobuf::{self, Reader, Varints, Wire, zigzag};
use std::borrow::Cow;
use std::fmt;

/// Why a tile cannot be read
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The protobuf under it is malformed
    Protobuf(protobuf::Error),
    /// A feature's property names a key or a value its layer does not have
    PropertyOutOfRange {
        /// The layer's name
        layer: String,
    },
    /// A feature's properties end with a key without its value
    KeyWithoutValue {
        /// The layer's name
        layer: String,
    },
    /// A geometry's `MoveTo` or `LineTo` says more points than its coordinates hold
    CommandPastCoordinates,
    /// A geometry's command is none of `MoveTo` (1), `LineTo` (2) and `ClosePath` (7)
    Command(u64),
    /// A layer's extent is 0: its points have no place in the tile
    NoExtent {
        /// The layer's name
        layer: String,
    },
    /// A layer's extent, or a property's index, past 32 bits
    NumberTooLarge,
    /// The tile is 4 GiB or more: its columns index it in 32 bits
    TileTooLarge,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Protobuf(error) => write!(f, "mvt: {error}"),
            Error::PropertyOutOfRange { layer } => {
                write!(f, "mvt: a property past the keys or values of layer {layer}")
            }
            Error::KeyWithoutValue { layer } => write!(f, "mvt: a property's key without its value in layer {layer}"),
            Error::CommandPastCoordinates => write!(f, "mvt: a geometry's command past its coordinates"),
            Error::Command(id) => write!(f, "mvt: geometry command {id}"),
            Error::NoExtent { layer } => write!(f, "mvt: layer {layer} of extent 0"),
            Error::NumberTooLarge => write!(f, "mvt: an extent or a property index past 32 bits"),
            Error::TileTooLarge => write!(f, "mvt: a tile of 4 GiB or more"),
        }
    }
}

impl std::error::Error for Error {}

impl From<protobuf::Error> for Error {
    fn from(error: protobuf::Error) -> Self {
        Error::Protobuf(error)
    }
}

/// A feature's geometry type, numbered as MVT numbers them
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum GeometryType {
    /// Not said
    Unknown = 0,
    /// Points
    Point = 1,
    /// Lines
    Line = 2,
    /// Polygons
    Polygon = 3,
}

/// A property's value
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    /// A string
    String(&'a str),
    /// A number (floats, doubles and integers alike)
    Number(f64),
    /// A boolean
    Bool(bool),
}

impl<'a> Value<'a> {
    /// Its number; None for a string or a boolean
    #[must_use]
    pub fn number(self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(n),
            _ => None,
        }
    }

    /// Its string; None for a number or a boolean
    #[must_use]
    pub fn string(self) -> Option<&'a str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }
}

/// What a value of a layer is, in its column `value_types`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ValueType {
    /// A string: its text in `text`, at `value_text`
    String = 0,
    /// A number, in `value_numbers`
    Number = 1,
    /// A boolean, 0 or 1 in `value_numbers`
    Bool = 2,
}

/// A layer of a tile, in columns. A feature `f` has the point lists `feature_list_start[f]` to
/// `feature_list_start[f + 1]`; a list `l` the points `point_list_start[l]` to `point_list_start[l + 1]`; its
/// properties are the (key, value) pairs `tags[feature_tag_start[f]..feature_tag_start[f + 1]]`, indices into the
/// layer's keys and values, whose strings are ranges of `text`.
#[derive(Clone, Debug, PartialEq)]
pub struct TileLayer {
    /// Its name
    pub name: String,
    /// Tile units across the tile
    pub extent: u32,
    geometry_types: Vec<GeometryType>,
    ids: Vec<Option<u64>>,
    points: Vec<[i32; 2]>,
    point_list_start: Vec<u32>,
    feature_list_start: Vec<u32>,
    tags: Vec<[u32; 2]>,
    feature_tag_start: Vec<u32>,
    outlines: Outlines,
    /// The keys' and the string values' text, one after the other
    text: String,
    key_text: Vec<[u32; 2]>,
    value_types: Vec<ValueType>,
    value_numbers: Vec<f64>,
    value_text: Vec<[u32; 2]>,
}

/// The outlines written apart from their polygons' rings (`writer::LayerWriter::polygon`), a few features' of a tile
/// made from others and none of a server's tile
#[derive(Clone, Debug, Default, PartialEq)]
struct Outlines {
    /// The features that have one, in increasing order
    features: Vec<u32>,
    /// Per outline, its first line, and the end
    line_start: Vec<u32>,
    lines: PointLists,
}

/// Point lists one after the other: list `l` starts at the point `start[l]`, and stops where the next one starts
#[derive(Clone, Debug, Default, PartialEq)]
struct PointLists {
    points: Vec<[i32; 2]>,
    start: Vec<u32>,
}

impl Outlines {
    /// The lines of the outline of `feature`; None where its rings are its outline
    fn of(&self, feature: usize) -> Option<impl ExactSizeIterator<Item = &[[i32; 2]]>> {
        let k = self.features.binary_search(&(feature as u32)).ok()?;
        let end = |ends: &[u32], next: usize, last: usize| ends.get(next).map_or(last, |&end| end as usize);
        let lines = self.line_start[k] as usize..end(&self.line_start, k + 1, self.lines.start.len());
        let PointLists { points, start } = &self.lines;

        Some(lines.map(move |l| &points[start[l] as usize..end(start, l + 1, points.len())]))
    }
}

impl TileLayer {
    /// The bytes its columns take of the memory, for a cache weighed in bytes (`source_tiles`)
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        self.name.len()
            + self.geometry_types.len()
            + size_of_val(&self.ids[..])
            + size_of_val(&self.points[..])
            + size_of_val(&self.point_list_start[..])
            + size_of_val(&self.feature_list_start[..])
            + size_of_val(&self.tags[..])
            + size_of_val(&self.feature_tag_start[..])
            + size_of_val(&self.outlines.features[..])
            + size_of_val(&self.outlines.line_start[..])
            + size_of_val(&self.outlines.lines.points[..])
            + size_of_val(&self.outlines.lines.start[..])
            + self.text.len()
            + size_of_val(&self.key_text[..])
            + self.value_types.len()
            + size_of_val(&self.value_numbers[..])
            + size_of_val(&self.value_text[..])
    }

    /// A layer without name or feature, of the specification's default extent, before it is read
    fn empty() -> Self {
        Self {
            name: String::new(),
            extent: 4096,
            geometry_types: Vec::new(),
            ids: Vec::new(),
            points: Vec::new(),
            point_list_start: Vec::new(),
            feature_list_start: Vec::new(),
            tags: Vec::new(),
            feature_tag_start: Vec::new(),
            outlines: Outlines::default(),
            text: String::new(),
            key_text: Vec::new(),
            value_types: Vec::new(),
            value_numbers: Vec::new(),
            value_text: Vec::new(),
        }
    }

    /// Its number of features
    #[must_use]
    pub fn len(&self) -> usize {
        self.geometry_types.len()
    }

    /// Whether it has no feature
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.geometry_types.is_empty()
    }

    /// Its features, in the tile's order
    pub fn features(&self) -> impl ExactSizeIterator<Item = TileFeature<'_>> {
        (0..self.len()).map(|index| TileFeature { layer: self, index })
    }

    /// Its feature at `index`, if it has one
    #[must_use]
    pub fn feature(&self, index: usize) -> Option<TileFeature<'_>> {
        (index < self.len()).then_some(TileFeature { layer: self, index })
    }

    /// Its keys, by index
    pub fn keys(&self) -> impl ExactSizeIterator<Item = &str> {
        self.key_text.iter().map(|&range| self.text_at(range))
    }

    /// Its key at `index`
    #[must_use]
    pub fn key(&self, index: usize) -> Option<&str> {
        self.key_text.get(index).map(|&range| self.text_at(range))
    }

    /// Its value at `index`
    #[must_use]
    pub fn value(&self, index: usize) -> Option<Value<'_>> {
        let number = *self.value_numbers.get(index)?;

        Some(match self.value_types.get(index)? {
            ValueType::String => Value::String(self.text_at(*self.value_text.get(index)?)),
            ValueType::Number => Value::Number(number),
            ValueType::Bool => Value::Bool(number != 0.0),
        })
    }

    fn text_at(&self, [start, end]: [u32; 2]) -> &str {
        &self.text[start as usize..end as usize]
    }

    /// Per feature, its geometry type (the columns, for a boundary that hands them over as they are)
    #[must_use]
    pub fn geometry_types(&self) -> &[GeometryType] {
        &self.geometry_types
    }

    /// Every point of the layer, one feature's after the other
    #[must_use]
    pub fn points(&self) -> &[[i32; 2]] {
        &self.points
    }

    /// Per point list, its first point in `points`, and the end
    #[must_use]
    pub fn point_list_start(&self) -> &[u32] {
        &self.point_list_start
    }

    /// Per feature, its first point list, and the end
    #[must_use]
    pub fn feature_list_start(&self) -> &[u32] {
        &self.feature_list_start
    }

    /// The features' properties, one feature's after the other: a key's index and a value's
    #[must_use]
    pub fn tags(&self) -> &[[u32; 2]] {
        &self.tags
    }

    /// Per feature, its first property in `tags`, and the end
    #[must_use]
    pub fn feature_tag_start(&self) -> &[u32] {
        &self.feature_tag_start
    }
}

/// A feature of a layer: its place in the layer's columns
#[derive(Clone, Copy, Debug)]
pub struct TileFeature<'a> {
    layer: &'a TileLayer,
    index: usize,
}

impl<'a> TileFeature<'a> {
    /// Its geometry type
    #[must_use]
    pub fn geometry_type(self) -> GeometryType {
        self.layer.geometry_types[self.index]
    }

    /// Its place in its layer
    #[must_use]
    pub fn index(self) -> usize {
        self.index
    }

    /// Its properties as indices of its layer's keys and values (`TileLayer::key`, `TileLayer::value`)
    #[must_use]
    pub fn tags(self) -> &'a [[u32; 2]] {
        let layer = self.layer;

        &layer.tags[layer.feature_tag_start[self.index] as usize..layer.feature_tag_start[self.index + 1] as usize]
    }

    /// Its id, if it has one
    #[must_use]
    pub fn id(self) -> Option<u64> {
        self.layer.ids[self.index]
    }

    /// Its point lists, in tile units
    pub fn geometry(self) -> impl ExactSizeIterator<Item = &'a [[i32; 2]]> {
        let layer = self.layer;
        let lists = layer.feature_list_start[self.index] as usize..layer.feature_list_start[self.index + 1] as usize;

        lists
            .map(|list| &layer.points[layer.point_list_start[list] as usize..layer.point_list_start[list + 1] as usize])
    }

    /// The lines a polygon is outlined by where its rings are not: those of a tile made from others, whose rings run
    /// along the edges of the tiles they were cut to. None: its rings, each closed
    #[must_use]
    pub fn outline(self) -> Option<impl ExactSizeIterator<Item = &'a [[i32; 2]]>> {
        self.layer.outlines.of(self.index)
    }

    /// Its properties, keys and values, in the tile's order
    pub fn properties(self) -> impl DoubleEndedIterator<Item = (&'a str, Value<'a>)> {
        let layer = self.layer;

        // The indices were checked against the keys and values when the layer was read
        self.tags()
            .iter()
            .filter_map(|&[key, value]| Some((layer.key(key as usize)?, layer.value(value as usize)?)))
    }

    /// Its property of key `key`, the last one written when there are several (as `MapLibre` keeps it)
    #[must_use]
    pub fn property(self, key: &str) -> Option<Value<'a>> {
        self.properties().rfind(|&(k, _)| k == key).map(|(_, v)| v)
    }
}

/// What a ring of a polygon feature is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingKind {
    /// It starts a polygon
    Outline,
    /// A hole of the polygon started before it
    Hole,
}

/// The way the outlines of a polygon feature turn, from its rings in their order. The specification's turn clockwise on
/// screen, its holes the other way; a version 1 tile's may do the opposite, so an outline is a ring turning as the
/// feature's first one, as MapLibre reads them (`classifyRings`)
#[derive(Clone, Copy, Debug, Default)]
pub struct RingTurns {
    /// Whether the outlines turn the other way than the specification's, once a ring with an area is read
    reversed: Option<bool>,
}

impl RingTurns {
    /// What the next ring is, from its signed `area` (positive turning clockwise on screen, y down); none for a ring
    /// without an area
    pub fn kind(&mut self, area: f64) -> Option<RingKind> {
        if area == 0.0 {
            return None;
        }

        let turned = area < 0.0;

        Some(if *self.reversed.get_or_insert(turned) == turned {
            RingKind::Outline
        } else {
            RingKind::Hole
        })
    }

    /// Whether the feature's rings turn the other way than the specification's
    #[must_use]
    pub fn reversed(self) -> bool {
        self.reversed == Some(true)
    }
}

/// Twice a ring's signed area in tile units: positive when it turns clockwise on screen (y down)
fn twice_area(ring: &[[i32; 2]]) -> f64 {
    let n = ring.len();

    (0..n)
        .map(|i| {
            let ([x0, y0], [x1, y1]) = (ring[i], ring[(i + 1) % n]);

            // Floats: the points of a malformed tile, anywhere in 32 bits, would overflow 64-bit integers. Exact up to
            // coordinates of some 2^25 units
            f64::from(x0) * f64::from(y1) - f64::from(x1) * f64::from(y0)
        })
        .sum()
}

/// The polygons of a feature's `rings`: each its outline, then its holes; the rings without an area left out
#[must_use]
pub fn polygons<'a>(rings: impl Iterator<Item = &'a [[i32; 2]]>) -> Vec<Vec<&'a [[i32; 2]]>> {
    let mut polygons: Vec<Vec<&[[i32; 2]]>> = Vec::new();
    let mut turns = RingTurns::default();

    for ring in rings {
        match (turns.kind(twice_area(ring)), polygons.last_mut()) {
            (Some(RingKind::Hole), Some(polygon)) => polygon.push(ring),
            (Some(_), _) => polygons.push(vec![ring]),
            (None, _) => {}
        }
    }

    polygons
}

/// The layers of a tile whose names `wanted` takes, in the tile's order
///
/// # Errors
///
/// The tile is malformed (`Error`)
pub fn decode(bytes: &[u8], wanted: impl Fn(&str) -> bool) -> Result<Vec<TileLayer>, Error> {
    read_tile(bytes, wanted, true)
}

/// The layers of a tile whose names `wanted` takes, their features without their geometry (no point list): what a
/// style reads of them, read in a fraction of the time
///
/// # Errors
///
/// The tile is malformed (`Error`), but for its geometry, not read
pub fn decode_without_geometry(bytes: &[u8], wanted: impl Fn(&str) -> bool) -> Result<Vec<TileLayer>, Error> {
    read_tile(bytes, wanted, false)
}

fn read_tile(bytes: &[u8], wanted: impl Fn(&str) -> bool, geometry: bool) -> Result<Vec<TileLayer>, Error> {
    if u32::try_from(bytes.len()).is_err() {
        return Err(Error::TileTooLarge);
    }

    let mut reader = Reader::new(bytes);
    let mut layers = Vec::new();

    while let Some((number, value)) = reader.field()? {
        if let (3, Wire::Bytes(layer)) = (number, value)
            && wanted(&layer_name(layer)?)
        {
            layers.push(read_layer(layer, geometry)?);
        }
    }

    Ok(layers)
}

/// The feature `index` of the layer `name`, without its geometry, read alone: the other layers are skipped after their
/// name, the other features of its layer without being read, and only the keys and values it uses are kept. What a
/// pick reads of a tile. The layer returned holds that one feature, at index 0; None if the tile has no such feature.
///
/// # Errors
///
/// The tile is malformed where it was read (`Error`)
pub fn decode_one_feature(bytes: &[u8], name: &str, index: usize) -> Result<Option<TileLayer>, Error> {
    if u32::try_from(bytes.len()).is_err() {
        return Err(Error::TileTooLarge);
    }

    let mut reader = Reader::new(bytes);

    while let Some((number, value)) = reader.field()? {
        if let (3, Wire::Bytes(layer)) = (number, value)
            && layer_name(layer)? == name
        {
            return read_one_feature(layer, index);
        }
    }

    Ok(None)
}

/// A layer's name, read before the rest of it
fn layer_name(bytes: &[u8]) -> Result<Cow<'_, str>, Error> {
    let mut reader = Reader::new(bytes);

    while let Some((number, value)) = reader.field()? {
        if let (1, Wire::Bytes(name)) = (number, value) {
            return Ok(String::from_utf8_lossy(name));
        }
    }

    Ok(Cow::Borrowed(""))
}

/// The layer's feature `index` alone (`decode_one_feature`): its keys and values, still bytes, are kept aside while
/// the layer is walked, then only the ones its properties name are read, numbered again from 0
fn read_one_feature(bytes: &[u8], index: usize) -> Result<Option<TileLayer>, Error> {
    let mut reader = Reader::new(bytes);
    let (mut keys, mut values, mut feature, mut features) = (Vec::new(), Vec::new(), None, 0);
    let mut layer = TileLayer::empty();

    while let Some((number, value)) = reader.field()? {
        match (number, value) {
            (1, Wire::Bytes(name)) => layer.name = String::from_utf8_lossy(name).into_owned(),
            (2, Wire::Bytes(bytes)) => {
                if features == index {
                    feature = Some(bytes);
                }
                features += 1;
            }
            (3, Wire::Bytes(key)) => keys.push(key),
            (4, Wire::Bytes(value)) => values.push(value),
            (5, Wire::Varint(extent)) => layer.extent = u32::try_from(extent).map_err(|_| Error::NumberTooLarge)?,
            _ => {}
        }
    }

    let Some(feature) = feature else {
        return Ok(None);
    };

    if layer.extent == 0 {
        return Err(Error::NoExtent { layer: layer.name });
    }

    read_feature(feature, &mut layer, false)?;

    // The feature's properties, as indices of the whole layer's keys and values, become indices of the ones kept
    let tags = std::mem::take(&mut layer.tags);

    for [key, value] in tags {
        let (Some(key), Some(value)) = (keys.get(key as usize), values.get(value as usize)) else {
            return Err(Error::PropertyOutOfRange { layer: layer.name });
        };
        let range = push_text(&mut layer.text, key);

        layer.key_text.push(range);
        read_value(value, &mut layer)?;
        layer
            .tags
            .push([layer.key_text.len() as u32 - 1, layer.value_types.len() as u32 - 1]);
    }
    layer.point_list_start.push(0);
    layer.feature_list_start.push(0);
    layer.feature_tag_start.push(layer.tags.len() as u32);

    Ok(Some(layer))
}

fn read_layer(bytes: &[u8], geometry: bool) -> Result<TileLayer, Error> {
    let mut reader = Reader::new(bytes);
    let mut layer = TileLayer::empty();

    while let Some((number, value)) = reader.field()? {
        match (number, value) {
            (1, Wire::Bytes(name)) => layer.name = String::from_utf8_lossy(name).into_owned(),
            (2, Wire::Bytes(feature)) => read_feature(feature, &mut layer, geometry)?,
            (3, Wire::Bytes(key)) => {
                let range = push_text(&mut layer.text, key);

                layer.key_text.push(range);
            }
            (4, Wire::Bytes(value)) => read_value(value, &mut layer)?,
            (5, Wire::Varint(extent)) => layer.extent = u32::try_from(extent).map_err(|_| Error::NumberTooLarge)?,
            _ => {}
        }
    }
    if layer.extent == 0 {
        return Err(Error::NoExtent { layer: layer.name });
    }

    // The ends of the last feature's lists and properties
    layer.point_list_start.push(layer.points.len() as u32);
    layer.feature_list_start.push((layer.point_list_start.len() - 1) as u32);
    layer.feature_tag_start.push(layer.tags.len() as u32);

    let (keys, values) = (layer.key_text.len(), layer.value_types.len());

    if !layer
        .tags
        .iter()
        .all(|&[k, v]| (k as usize) < keys && (v as usize) < values)
    {
        return Err(Error::PropertyOutOfRange { layer: layer.name });
    }

    Ok(layer)
}

/// A string's bytes added to `text` (invalid UTF-8 replaced), its range there
fn push_text(text: &mut String, bytes: &[u8]) -> [u32; 2] {
    let start = text.len() as u32;

    text.push_str(&String::from_utf8_lossy(bytes));

    [start, text.len() as u32]
}

fn read_feature(bytes: &[u8], layer: &mut TileLayer, geometry: bool) -> Result<(), Error> {
    let mut reader = Reader::new(bytes);
    let (mut id, mut geometry_type) = (None, GeometryType::Unknown);

    layer.feature_list_start.push(layer.point_list_start.len() as u32);
    layer.feature_tag_start.push(layer.tags.len() as u32);
    while let Some((number, value)) = reader.field()? {
        match (number, value) {
            (1, Wire::Varint(value)) => id = Some(value),
            (2, Wire::Bytes(tags)) => read_tags(tags, &mut layer.tags, &layer.name)?,
            (3, Wire::Varint(value)) => {
                geometry_type = match value {
                    1 => GeometryType::Point,
                    2 => GeometryType::Line,
                    3 => GeometryType::Polygon,
                    _ => GeometryType::Unknown,
                };
            }
            (4, Wire::Bytes(commands)) if geometry => {
                read_geometry(commands, &mut layer.points, &mut layer.point_list_start)?;
            }
            (writer::OUTLINE, Wire::Bytes(commands)) if geometry => {
                let Outlines {
                    features,
                    line_start,
                    lines,
                } = &mut layer.outlines;

                features.push(layer.geometry_types.len() as u32);
                line_start.push(lines.start.len() as u32);
                read_geometry(commands, &mut lines.points, &mut lines.start)?;
            }
            _ => {}
        }
    }
    layer.geometry_types.push(geometry_type);
    layer.ids.push(id);

    Ok(())
}

/// A feature's properties: pairs of indices, a key's then a value's
fn read_tags(bytes: &[u8], tags: &mut Vec<[u32; 2]>, layer: &str) -> Result<(), Error> {
    let index = |v: Result<u64, protobuf::Error>| u32::try_from(v?).map_err(|_| Error::NumberTooLarge);
    let mut varints = Varints::new(bytes);

    while let Some(key) = varints.next() {
        let value = varints.next().ok_or_else(|| Error::KeyWithoutValue {
            layer: layer.to_owned(),
        })?;

        tags.push([index(key)?, index(value)?]);
    }

    Ok(())
}

fn read_value(bytes: &[u8], layer: &mut TileLayer) -> Result<(), Error> {
    let mut reader = Reader::new(bytes);
    // The last field read wins; a value with none is an empty string
    let mut value = (ValueType::String, 0.0, &[][..]);

    while let Some((number, wire)) = reader.field()? {
        value = match (number, wire) {
            (1, Wire::Bytes(s)) => (ValueType::String, 0.0, s),
            (2, Wire::Fixed32(b)) => (ValueType::Number, f64::from(f32::from_le_bytes(b)), &[][..]),
            (3, Wire::Fixed64(b)) => (ValueType::Number, f64::from_le_bytes(b), &[][..]),
            // int64 in two's complement
            (4, Wire::Varint(v)) => (ValueType::Number, v.cast_signed() as f64, &[][..]),
            (5, Wire::Varint(v)) => (ValueType::Number, v as f64, &[][..]),
            (6, Wire::Varint(v)) => (ValueType::Number, zigzag(v) as f64, &[][..]),
            (7, Wire::Varint(v)) => (ValueType::Bool, f64::from(u8::from(v != 0)), &[][..]),
            _ => continue,
        };
    }

    let (value_type, number, text) = value;
    let range = if value_type == ValueType::String {
        push_text(&mut layer.text, text)
    } else {
        // Empty, where the text is: the ranges stay in ascending order
        [layer.text.len() as u32; 2]
    };

    layer.value_types.push(value_type);
    layer.value_numbers.push(number);
    layer.value_text.push(range);

    Ok(())
}

/// A geometry's commands (`MoveTo` 1, `LineTo` 2, `ClosePath` 7) as point lists: each `MoveTo` starts one, a
/// `LineTo` before any `MoveTo` is left out, a `ClosePath` repeats the list's first point. The points are added to
/// `points`, where each list starts among them to `list_start`
fn read_geometry(bytes: &[u8], points: &mut Vec<[i32; 2]>, list_start: &mut Vec<u32>) -> Result<(), Error> {
    let mut varints = Varints::new(bytes);
    let mut cursor = [0i64; 2];
    // The first point of the current list in `points`, none before a `MoveTo`
    let mut start: Option<usize> = None;

    while let Some(command) = varints.next() {
        let command = command?;
        let (id, count) = (command & 7, command >> 3);

        match id {
            1 | 2 => {
                // Each point takes two varints: a count past them is an error once they run out
                for _ in 0..count {
                    let mut delta = || {
                        varints
                            .next()
                            .ok_or(Error::CommandPastCoordinates)?
                            .map_err(Error::from)
                    };
                    let (dx, dy) = (delta()?, delta()?);

                    cursor[0] = cursor[0].wrapping_add(zigzag(dx));
                    cursor[1] = cursor[1].wrapping_add(zigzag(dy));
                    if id == 1 {
                        start = Some(points.len());
                        list_start.push(points.len() as u32);
                    }
                    if start.is_some() {
                        points.push(cursor.map(|c| c.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32));
                    }
                }
            }
            // Once whatever its count, which the specification sets to 1
            7 => {
                if let Some(first) = start.map(|s| points[s]) {
                    points.push(first);
                }
            }
            _ => return Err(Error::Command(id)),
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_polygon_s_outline_turns_as_its_feature_s_first_ring() {
        let outline = [[0, 0], [90, 0], [90, 90], [0, 90]];
        let hole = [[10, 10], [10, 30], [30, 30], [30, 10]];
        let flat = [[0, 5], [10, 5], [20, 5]];
        let other = [[100, 0], [120, 0], [120, 20], [100, 20]];
        let turned = |mut ring: [[i32; 2]; 4]| {
            ring.reverse();

            ring
        };
        let holes = |rings: &[&[[i32; 2]]]| polygons(rings.iter().copied()).iter().map(Vec::len).collect::<Vec<_>>();

        assert_eq!(holes(&[&flat, &outline, &hole, &flat, &other]), [2, 1]);
        assert_eq!(
            holes(&[&flat, &turned(outline), &turned(hole), &flat, &turned(other)]),
            [2, 1]
        );
        assert_eq!(holes(&[&flat]).len(), 0);
    }

    #[test]
    fn a_layer_of_extent_0_is_refused() {
        let feature = bytes_field(2, &varint_field(3, 1));
        let layer = [bytes_field(1, b"l"), feature, varint_field(5, 0)].concat();
        let tile = bytes_field(3, &layer);
        let refused = Error::NoExtent { layer: "l".to_owned() };

        assert_eq!(decode(&tile, |_| true), Err(refused.clone()));
        assert_eq!(decode_one_feature(&tile, "l", 0), Err(refused));
    }

    #[test]
    fn the_last_of_the_same_properties_is_the_one_read() {
        let value = |text: &[u8]| bytes_field(4, &bytes_field(1, text));
        let feature = bytes_field(2, &bytes_field(2, &[0, 0, 0, 1]));
        let layer = [
            bytes_field(1, b"l"),
            feature,
            bytes_field(3, b"k"),
            value(b"a"),
            value(b"b"),
        ]
        .concat();
        let layers = decode(&bytes_field(3, &layer), |_| true).expect("a tile");

        assert_eq!(layers[0].feature(0).unwrap().property("k"), Some(Value::String("b")));
    }

    #[test]
    fn a_ring_as_wide_as_32_bits_is_measured() {
        let (low, high) = (i32::MIN, i32::MAX);
        let ring = [[low, low], [high, low], [high, high], [low, high]];

        assert_eq!(polygons([&ring[..]].into_iter()).len(), 1);
    }

    // A writer of these tests alone: the reader is not checked against `writer`, and some of its tiles are malformed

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
        let feature = building.features().next().expect("a feature");

        assert_eq!((building.name.as_str(), building.extent), ("building", 4096));
        assert_eq!(
            (feature.id(), feature.geometry_type()),
            (Some(7), GeometryType::Polygon)
        );
        // Closed: the first point again at the end
        assert_eq!(
            feature.geometry().collect::<Vec<_>>(),
            [&[[10, 10], [30, 10], [30, 30], [10, 30], [10, 10]][..]]
        );
        assert_eq!(feature.property("render_height"), Some(Value::Number(12.5)));
        assert_eq!(feature.property("colour"), None);

        let place = layers[1].features().next().expect("a feature");

        assert_eq!(place.geometry().collect::<Vec<_>>(), [&[[100, 200]][..]]);
        assert_eq!(place.property("name").and_then(Value::string), Some("Paris"));
        assert_eq!(place.id(), None);
    }

    #[test]
    fn reads_only_the_layers_asked_for() {
        let layers = decode(&tile(), |name| name == "place").expect("a tile");

        assert_eq!(layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["place"]);
    }

    #[test]
    fn without_their_geometry_the_features_keep_their_types_and_properties() {
        let (whole, bare) = (
            decode(&tile(), |_| true).expect("a tile"),
            decode_without_geometry(&tile(), |_| true).expect("a tile"),
        );

        for (whole, bare) in whole.iter().zip(&bare) {
            assert_eq!(bare.geometry_types(), whole.geometry_types());
            assert_eq!(bare.tags(), whole.tags());
            assert_eq!(bare.points(), [[0i32; 2]; 0]);
            assert!(bare.features().all(|f| f.geometry().len() == 0));
        }
    }

    #[test]
    fn the_columns_say_where_each_feature_is() {
        let layers = decode(&tile(), |_| true).expect("a tile");
        let building = &layers[0];

        assert_eq!(building.feature_list_start(), [0, 1]);
        assert_eq!(building.point_list_start(), [0, 5]);
        assert_eq!(building.feature_tag_start(), [0, 1]);
        assert_eq!(building.tags(), [[0, 0]]);
        assert_eq!(building.key(0), Some("render_height"));
        assert_eq!(building.value(0), Some(Value::Number(12.5)));
    }

    #[test]
    fn one_feature_read_alone_has_the_properties_of_the_whole_read() {
        let bytes = tile();

        for layer in decode_without_geometry(&bytes, |_| true).expect("a tile") {
            for feature in layer.features() {
                let alone = decode_one_feature(&bytes, &layer.name, feature.index())
                    .expect("a tile")
                    .expect("the feature");
                let read = alone.feature(0).expect("its one feature");

                assert_eq!((alone.len(), alone.extent), (1, layer.extent));
                assert_eq!(
                    (read.id(), read.geometry_type()),
                    (feature.id(), feature.geometry_type())
                );
                assert_eq!(
                    read.properties().collect::<Vec<_>>(),
                    feature.properties().collect::<Vec<_>>()
                );
            }
        }
        assert_eq!(decode_one_feature(&bytes, "place", 1), Ok(None));
        assert_eq!(decode_one_feature(&bytes, "water", 0), Ok(None));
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

        assert_eq!(
            decode(&bytes_field(3, &layer), |_| true),
            Err(Error::PropertyOutOfRange { layer: "l".into() })
        );

        // A LineTo of 5 points with 2 coordinates
        let feature = bytes_field(2, &packed_field(4, &[9, 0, 0, 42, 1, 1]));

        assert_eq!(
            decode(&bytes_field(3, &[bytes_field(1, b"l"), feature].concat()), |_| true),
            Err(Error::CommandPastCoordinates)
        );

        // The tile cut short anywhere: an error or fewer layers, never a panic
        let whole = tile();

        for end in 1..whole.len() {
            let _ = decode(&whole[..end], |_| true);
        }
    }
}
