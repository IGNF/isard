//! A GeoArrow geometry column read from its buffers into a layer's columns: its chunks' offsets and coordinates as an
//! Arrow table holds them (apache-arrow's `Data`: a list's offsets sliced to its chunk's rows, its child's whole), its
//! levels gathered from 0 across the chunks, then taken in the layer's kind (circles take points and multipoints, lines
//! lines, multilines and the rings of polygons, fills polygons and multipolygons). The coordinates are copied once, x
//! and y as they are: the caller converts them from the column's CRS. A column of WKB is read geometry by geometry
//! (`wkb`).
//!
//! The application's Arrow library (apache-arrow, DuckDB-Wasm, parquet-wasm) holds the table; its buffers are listed
//! by the caller, isard does not depend on one.

use super::wkb;
use crate::features::geometry::{Geometry, GeometryWriter, Kind};
use serde_json::Value;
use std::fmt;

/// A native GeoArrow encoding: how many lists its coordinates are nested in
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    /// `geoarrow.point`: a coordinate a row
    Point,
    /// `geoarrow.linestring`
    LineString,
    /// `geoarrow.polygon`
    Polygon,
    /// `geoarrow.multipoint`
    MultiPoint,
    /// `geoarrow.multilinestring`
    MultiLineString,
    /// `geoarrow.multipolygon`
    MultiPolygon,
}

impl Encoding {
    /// The encoding of a GeoArrow extension's name past `geoarrow.` (`multipolygon`); None for another
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "point" => Self::Point,
            "linestring" => Self::LineString,
            "polygon" => Self::Polygon,
            "multipoint" => Self::MultiPoint,
            "multilinestring" => Self::MultiLineString,
            "multipolygon" => Self::MultiPolygon,
            _ => return None,
        })
    }

    /// Its name past `geoarrow.`
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Point => "point",
            Self::LineString => "linestring",
            Self::Polygon => "polygon",
            Self::MultiPoint => "multipoint",
            Self::MultiLineString => "multilinestring",
            Self::MultiPolygon => "multipolygon",
        }
    }

    /// The lists above its coordinates
    #[must_use]
    pub fn depth(self) -> usize {
        match self {
            Self::Point => 0,
            Self::LineString | Self::MultiPoint => 1,
            Self::Polygon | Self::MultiLineString => 2,
            Self::MultiPolygon => 3,
        }
    }
}

/// How a geometry column is encoded: a native encoding, or WKB
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnEncoding {
    /// Coordinates in nested lists
    Native(Encoding),
    /// `geoarrow.wkb`: a binary a row
    Wkb,
}

impl ColumnEncoding {
    /// The encoding of a GeoArrow extension's name past `geoarrow.`, or of GeoParquet's `encoding` (any case)
    fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();

        if name == "wkb" {
            return Some(Self::Wkb);
        }
        Encoding::from_name(&name).map(Self::Native)
    }
}

/// A field of the table's schema, as far as finding its geometry goes
#[derive(Clone, Copy, Debug)]
pub struct Field<'a> {
    /// Its name
    pub name: &'a str,
    /// Its `ARROW:extension:name`, if any
    pub extension: Option<&'a str>,
    /// Its `ARROW:extension:metadata` (JSON), if any
    pub metadata: Option<&'a str>,
}

/// The table's geometry column: its name, its encoding, the name of its CRS (None for longitudes and latitudes)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeometryField {
    /// The column's name
    pub name: String,
    /// How it is encoded
    pub encoding: ColumnEncoding,
    /// The name of its CRS (`EPSG:2154`), from a string or a PROJJSON's `id`; None for longitudes and latitudes
    pub crs: Option<String>,
}

/// The table's geometry column: the first field with a GeoArrow extension, else the primary column of a GeoParquet
/// file's `geo` metadata
///
/// # Errors
/// When a GeoArrow extension is not one of the encodings read, the column's CRS is not known (`crs_name`), or the table
/// has no geometry column
pub fn geometry_field(fields: &[Field], geo: Option<&str>) -> Result<GeometryField, Error> {
    let json = |text: Option<&str>| text.and_then(|t| serde_json::from_str::<Value>(t).ok());

    for field in fields {
        let Some(name) = field.extension.and_then(|e| e.strip_prefix("geoarrow.")) else {
            continue;
        };
        let encoding = ColumnEncoding::from_name(name).ok_or_else(|| Error::Extension(name.to_owned()))?;
        let crs = json(field.metadata).as_ref().and_then(|m| m.get("crs")).map(crs_name);

        return Ok(GeometryField {
            name: field.name.to_owned(),
            encoding,
            crs: crs.transpose()?.flatten(),
        });
    }

    let geo = json(geo).ok_or(Error::NoGeometry)?;
    let primary = geo
        .get("primary_column")
        .and_then(Value::as_str)
        .ok_or(Error::NoGeometry)?;
    let column = geo
        .get("columns")
        .and_then(|c| c.get(primary))
        .ok_or(Error::NoGeometry)?;
    let encoding = column
        .get("encoding")
        .and_then(Value::as_str)
        .and_then(ColumnEncoding::from_name);

    Ok(GeometryField {
        name: primary.to_owned(),
        encoding: encoding.ok_or(Error::NoGeometry)?,
        crs: column.get("crs").map(crs_name).transpose()?.flatten(),
    })
}

/// A CRS as GeoArrow and GeoParquet give it, as a name: a string (`EPSG:2154`, `OGC:CRS84`, or PROJJSON in a string),
/// or a PROJJSON object by its `id`; None for null, read as longitudes and latitudes as a column that says nothing, and
/// for a PROJJSON object without `id` that describes them (`in_degrees_on_wgs84`)
///
/// # Errors
/// When another CRS is given that has no code (a custom or a compound one): its metres would be read as degrees
fn crs_name(crs: &Value) -> Result<Option<String>, Error> {
    match crs {
        Value::Null => Ok(None),
        Value::String(text) if text.trim_start().starts_with('{') => {
            crs_name(&serde_json::from_str(text).map_err(|_| Error::Crs("PROJJSON cut short".to_owned()))?)
        }
        Value::String(text) => Ok(Some(text.clone())),
        _ => match projjson_code(crs) {
            None if !in_degrees_on_wgs84(crs) => Err(Error::Crs(name_of(crs).unwrap_or("unnamed").to_owned())),
            code => Ok(code),
        },
    }
}

/// A PROJJSON object's `name`
fn name_of(object: &Value) -> Option<&str> {
    object.get("name")?.as_str()
}

/// The starts of the names (lowered, letters and digits alone) of the datums read as WGS 84 without a code, as EPSG
/// and ESRI (`D_WGS_1984`) write them, each followed or not by a realization (`ETRS89-FRA [RGF93 v1]`).
///
/// `isard_geodesy::datum` has the opposite rule for the text of a CRS: it compares the ellipsoid and takes any datum on
/// it as WGS 84 but a list of far ones. This crate cannot call it (it is under the domain's crates), so it knows no
/// ellipsoid and takes these names alone; any other is an error the application answers by naming the CRS. A CRS with a
/// code has its datum checked by the layer, with `isard_geodesy`
const WGS84_DATUMS: [&str; 9] = [
    "wgs84",
    "wgs1984",
    "worldgeodeticsystem1984",
    "etrs89",
    "etrs1989",
    "europeanterrestrialreferencesystem1989",
    "rgf93",
    "rgf1993",
    "reseaugeodesiquefrancais1993",
];

/// The whole names of the datums PROJ makes for a CRS given by an ellipsoid alone (`+ellps=GRS80`). A longer name is
/// another datum: `Unknown based on GRS 1980 ellipsoid using towgs84=-199.87,74.79,246.62` is shifted from WGS 84
const ELLIPSOID_ALONE_DATUMS: [&str; 2] = ["unknownbasedonwgs84ellipsoid", "unknownbasedongrs1980ellipsoid"];

/// Whether a PROJJSON object is a geographic CRS in degrees from Greenwich, on a datum of `WGS84_DATUMS` or
/// `ELLIPSOID_ALONE_DATUMS`. The order of its axes does not count: GeoArrow and GeoParquet always write the longitude
/// first
fn in_degrees_on_wgs84(crs: &Value) -> bool {
    let Some(datum) = crs.get("datum").or_else(|| crs.get("datum_ensemble")) else {
        return false;
    };
    let datum_name = name_of(datum).unwrap_or_default();
    let datum_name: String = datum_name
        .strip_prefix("D_")
        .unwrap_or(datum_name)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let on_wgs84 = WGS84_DATUMS.iter().any(|known| datum_name.starts_with(known))
        || ELLIPSOID_ALONE_DATUMS.contains(&datum_name.as_str());
    let from_greenwich = datum
        .get("prime_meridian")
        .and_then(|meridian| meridian.get("longitude"))
        .is_none_or(|longitude| longitude.as_f64() == Some(0.0));
    // The third axis, if any, is a height
    let in_degrees = crs
        .pointer("/coordinate_system/axis")
        .and_then(Value::as_array)
        .is_none_or(|axes| {
            axes.iter()
                .take(2)
                .filter_map(|axis| axis.get("unit"))
                .all(|unit| unit.as_str().or_else(|| name_of(unit)) == Some("degree"))
        });

    crs.get("type").and_then(Value::as_str) == Some("GeographicCRS") && on_wgs84 && from_greenwich && in_degrees
}

/// The authority and code of a PROJJSON object's `id` (`EPSG:2154`)
fn projjson_code(crs: &Value) -> Option<String> {
    let id = crs.get("id")?;
    let authority = id.get("authority")?.as_str()?;

    match id.get("code")? {
        Value::String(code) => Some(format!("{authority}:{code}")),
        Value::Number(code) => Some(format!("{authority}:{code}")),
        _ => None,
    }
}

/// A chunk's coordinates, as its innermost child holds them
#[derive(Clone, Copy, Debug)]
pub enum Coordinates<'a> {
    /// A fixed size list of `size` numbers a coordinate (`xy`, `xyz`, `xym`, `xyzm`); `z` whether the third is a height
    Interleaved {
        /// The numbers, coordinate after coordinate
        values: &'a [f64],
        /// Numbers a coordinate
        size: usize,
        /// Whether the third number is a height (`xyz`, `xyzm`), not a measure (`xym`)
        z: bool,
    },
    /// A struct of x, y and maybe z
    Separated {
        /// Each coordinate's x
        x: &'a [f64],
        /// Each coordinate's y
        y: &'a [f64],
        /// Each coordinate's height, if the column has them
        z: Option<&'a [f64]>,
    },
}

impl Coordinates<'_> {
    fn has_z(&self) -> bool {
        match self {
            Self::Interleaved { z, .. } => *z,
            Self::Separated { z, .. } => z.is_some(),
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Interleaved { values, size, .. } => values.len() / size.max(&1),
            Self::Separated { x, y, .. } => x.len().min(y.len()),
        }
    }
}

/// A chunk of a native column: its rows, each level's list offsets from the outermost, its coordinates
#[derive(Clone, Debug)]
pub struct Chunk<'a> {
    /// Its rows
    pub length: usize,
    /// Each list's offsets, from the outermost (sliced to the chunk's rows) to the one above the coordinates
    pub offsets: Vec<&'a [i32]>,
    /// The innermost child's coordinates
    pub coordinates: Coordinates<'a>,
    /// Whether each row has a geometry (Arrow's validity), None when all have one
    pub valid: Option<&'a [bool]>,
}

/// A chunk of a WKB column: each row's bytes from `offsets[i]` to `offsets[i + 1]`
#[derive(Clone, Copy, Debug)]
pub struct WkbChunk<'a> {
    /// Where each row's bytes start, one more than the rows
    pub offsets: &'a [i32],
    /// The rows' bytes end to end
    pub bytes: &'a [u8],
    /// Whether each row has a geometry (Arrow's validity), None when all have one
    pub valid: Option<&'a [bool]>,
}

/// Why a GeoArrow column cannot be read
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// An encoding the layer's kind does not draw (a polygon column given to circles)
    NotDrawnAs {
        /// The column's encoding
        encoding: Encoding,
        /// The layer's kind
        kind: Kind,
    },
    /// A chunk without the lists its encoding has, or offsets past their child
    Layout,
    /// A GeoArrow extension of an encoding not read (`geometry`, `box`: its name past `geoarrow.`)
    Extension(String),
    /// No field with a GeoArrow extension, nor GeoParquet metadata naming one
    NoGeometry,
    /// A CRS given without a code to find it by, that is not longitudes and latitudes on WGS 84 (its name)
    Crs(String),
    /// A WKB geometry that cannot be read
    Wkb(wkb::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NotDrawnAs { encoding, kind } => {
                let layer = match kind {
                    Kind::Points => "circles",
                    Kind::Lines => "lines",
                    Kind::Polygons => "fills",
                };

                write!(f, "a geoarrow.{} column is not drawn as {layer}", encoding.name())
            }
            Self::Layout => f.write_str("a GeoArrow column whose lists do not match its encoding"),
            Self::Extension(name) => write!(f, "a GeoArrow column of geoarrow.{name}, not read"),
            Self::NoGeometry => f.write_str("no GeoArrow geometry column in the table"),
            Self::Crs(name) => write!(
                f,
                "the geometry column's CRS ({name}) has no code, and is not in degrees on WGS 84, ETRS89 or RGF93: give \
                 its id in the column's metadata, or convert the table to a CRS that has one"
            ),
            Self::Wkb(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

/// A native column's chunks in one kind, a null row a feature without a geometry
///
/// # Errors
/// When the kind does not draw the encoding, or a chunk's lists do not match it
pub fn read(encoding: Encoding, chunks: &[Chunk], kind: Kind) -> Result<Geometry, Error> {
    let gathered = gather(chunks, encoding.depth())?;
    let rows = chunks.iter().map(|c| c.length).sum();
    let offsets = as_kind(encoding, gathered.offsets, rows, kind).ok_or(Error::NotDrawnAs { encoding, kind })?;

    let geometry = Geometry {
        kind,
        positions: gathered.positions,
        heights: gathered.heights,
        offsets,
    };

    // GeoArrow writes an empty point as `NaN NaN`
    let empty = |[x, y]: &[f64; 2]| x.is_nan() && y.is_nan();
    let empty_points = matches!(encoding, Encoding::Point) && geometry.positions.as_chunks::<2>().0.iter().any(empty);

    // Only a column that has nulls or empty points is written again
    Ok(
        if empty_points || chunks.iter().any(|c| c.valid.is_some_and(|v| v.contains(&false))) {
            without_null_rows(&geometry, chunks, empty_points)
        } else {
            geometry
        },
    )
}

/// The geometry less what its null rows hold (Arrow leaves anything under a null), and less its empty points (NaN) when
/// it is of points: those features without geometry
fn without_null_rows(geometry: &Geometry, chunks: &[Chunk], points: bool) -> Geometry {
    let mut out = Geometry {
        kind: geometry.kind,
        positions: Vec::with_capacity(geometry.positions.len()),
        heights: geometry.heights.as_ref().map(|h| Vec::with_capacity(h.len())),
        offsets: vec![vec![0]; geometry.offsets.len()],
    };
    let valid = chunks
        .iter()
        .flat_map(|c| (0..c.length).map(|row| c.valid.is_none_or(|v| v.get(row) == Some(&true))));

    for (row, valid) in valid.enumerate() {
        if !valid || (points && geometry.positions[2 * row].is_nan()) {
            let end = out.offsets[0].last().copied().unwrap_or(0);

            out.offsets[0].push(end);
            continue;
        }

        // The row's lists, level by level, down to its positions
        let (mut first, mut end) = (row, row + 1);

        for (from, to) in geometry.offsets.iter().zip(&mut out.offsets) {
            let base = to.last().copied().unwrap_or(0);
            let start = from[first];

            to.extend(from[first + 1..=end].iter().map(|&o| o - start + base));
            (first, end) = (start as usize, from[end] as usize);
        }
        out.positions.extend_from_slice(&geometry.positions[2 * first..2 * end]);
        if let (Some(to), Some(from)) = (&mut out.heights, &geometry.heights) {
            to.extend_from_slice(&from[first..end]);
        }
    }

    out
}

/// A WKB column's chunks in one kind, a row without a geometry (null, or no bytes) a feature without one
///
/// # Errors
/// When a row's bytes are not a WKB geometry
pub fn read_wkb(chunks: &[WkbChunk], kind: Kind) -> Result<Geometry, Error> {
    let mut writer = GeometryWriter::new(kind);

    for chunk in chunks {
        for (row, ends) in chunk.offsets.windows(2).enumerate() {
            writer.feature();

            let valid = chunk.valid.is_none_or(|v| v.get(row) == Some(&true));
            let bytes = chunk
                .bytes
                .get(ends[0] as usize..ends[1] as usize)
                .ok_or(Error::Layout)?;

            if valid && !bytes.is_empty() {
                wkb::write(bytes, &mut writer).map_err(Error::Wkb)?;
            }
        }
    }

    Ok(writer.finish())
}

/// A column's chunks gathered: each level's offsets from 0, the coordinates once
struct Gathered {
    offsets: Vec<Vec<u32>>,
    positions: Vec<f64>,
    heights: Option<Vec<f64>>,
}

fn gather(chunks: &[Chunk], depth: usize) -> Result<Gathered, Error> {
    let heights = chunks.first().is_some_and(|c| c.coordinates.has_z());
    let mut out = Gathered {
        offsets: vec![vec![0]; depth],
        positions: Vec::new(),
        heights: heights.then(Vec::new),
    };

    for chunk in chunks {
        // Each level's offsets for the chunk's rows, then the coordinates they span
        let (mut first, mut end) = (0, chunk.length);

        for level in 0..depth {
            let offsets = chunk.offsets.get(level).ok_or(Error::Layout)?;
            let rows = offsets.get(first..=end).ok_or(Error::Layout)?;

            if rows[0] < 0 || rows.windows(2).any(|w| w[1] < w[0]) {
                return Err(Error::Layout);
            }

            let out_level = &mut out.offsets[level];
            let base = *out_level.last().unwrap_or(&0) as i32 - rows[0];

            out_level.extend(rows[1..].iter().map(|&o| (o + base) as u32));
            (first, end) = (rows[0] as usize, rows[rows.len() - 1] as usize);
        }
        if end > chunk.coordinates.len() || first > end {
            return Err(Error::Layout);
        }
        copy_coordinates(&chunk.coordinates, first..end, &mut out);
    }

    Ok(out)
}

/// Coordinates `range` of a chunk appended
fn copy_coordinates(coordinates: &Coordinates, range: std::ops::Range<usize>, out: &mut Gathered) {
    match *coordinates {
        Coordinates::Interleaved { values, size: 2, .. } => {
            out.positions.extend_from_slice(&values[2 * range.start..2 * range.end]);
            if let Some(heights) = &mut out.heights {
                heights.resize(heights.len() + range.len(), 0.0);
            }
        }
        Coordinates::Interleaved { values, size, z } => {
            for i in range {
                out.positions.extend([values[size * i], values[size * i + 1]]);
                if let Some(heights) = &mut out.heights {
                    heights.push(if z { values[size * i + 2] } else { 0.0 });
                }
            }
        }
        Coordinates::Separated { x, y, z } => {
            out.positions.reserve(2 * range.len());
            for i in range.clone() {
                out.positions.extend([x[i], y[i]]);
            }
            if let Some(heights) = &mut out.heights {
                match z {
                    Some(z) => heights.extend_from_slice(&z[range]),
                    None => heights.resize(heights.len() + range.len(), 0.0),
                }
            }
        }
    }
}

/// 0, 1, … n: one entry a row
fn identity(n: usize) -> Vec<u32> {
    (0..=n as u32).collect()
}

/// For each entry of `outer`, its first entry two levels down
fn compose(outer: &[u32], inner: &[u32]) -> Vec<u32> {
    outer
        .iter()
        .map(|&o| inner.get(o as usize).copied().unwrap_or(0))
        .collect()
}

/// An encoding's levels as a kind takes them; None for one it does not draw
fn as_kind(encoding: Encoding, levels: Vec<Vec<u32>>, rows: usize, kind: Kind) -> Option<Vec<Vec<u32>>> {
    use Encoding::{LineString, MultiLineString, MultiPoint, MultiPolygon, Point, Polygon};

    let mut levels = levels.into_iter();
    let mut next = || levels.next().unwrap_or_else(|| vec![0]);

    Some(match (kind, encoding) {
        (Kind::Points, Point) => vec![identity(rows)],
        (Kind::Points, MultiPoint) => vec![next()],
        (Kind::Lines, LineString) => vec![identity(rows), next()],
        // A polygon's rings as lines: a feature's rings, from its polygons' for a multipolygon
        (Kind::Lines, MultiLineString | Polygon) => vec![next(), next()],
        (Kind::Lines, MultiPolygon) => {
            let (polygons, rings, positions) = (next(), next(), next());

            vec![compose(&polygons, &rings), positions]
        }
        (Kind::Polygons, Polygon) => vec![identity(rows), next(), next()],
        (Kind::Polygons, MultiPolygon) => vec![next(), next(), next()],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_that_go_back_or_below_0_are_an_error() {
        for offsets in [[0, 3, 1], [-1, 1, 3]] {
            let chunk = Chunk {
                length: 2,
                offsets: vec![&offsets],
                coordinates: Coordinates::Interleaved {
                    values: &[0.0; 6],
                    size: 2,
                    z: false,
                },
                valid: None,
            };

            assert_eq!(
                read(Encoding::LineString, &[chunk], Kind::Lines),
                Err(Error::Layout),
                "{offsets:?}"
            );
        }
    }

    #[test]
    fn two_chunks_of_polygons_gathered_from_0() {
        // Chunk 1: one triangle; chunk 2: a polygon of two rings, its lists sliced to its rows (offsets from 1)
        let interleaved = [0.0, 0.0, 1.0, 0.0, 1.0, 1.0];
        let separated = ([9.0, 2.0, 3.0, 2.0, 4.0, 5.0], [9.0, 2.0, 2.0, 3.0, 4.0, 4.0]);
        let chunks = [
            Chunk {
                length: 1,
                offsets: vec![&[0, 1], &[0, 3]],
                coordinates: Coordinates::Interleaved {
                    values: &interleaved,
                    size: 2,
                    z: false,
                },
                valid: None,
            },
            Chunk {
                length: 1,
                offsets: vec![&[1, 3], &[0, 1, 4, 6]],
                coordinates: Coordinates::Separated {
                    x: &separated.0,
                    y: &separated.1,
                    z: None,
                },
                valid: None,
            },
        ];
        let fills = read(Encoding::Polygon, &chunks, Kind::Polygons).unwrap();
        let lines = read(Encoding::Polygon, &chunks, Kind::Lines).unwrap();

        assert_eq!(fills.offsets, [vec![0, 1, 2], vec![0, 1, 3], vec![0, 3, 6, 8]]);
        assert_eq!(
            &fills.positions[6..],
            [2.0, 2.0, 3.0, 2.0, 2.0, 3.0, 4.0, 4.0, 5.0, 4.0]
        );
        assert_eq!(lines.offsets, [vec![0, 1, 3], vec![0, 3, 6, 8]]);
        assert_eq!(
            read(Encoding::Polygon, &chunks, Kind::Points),
            Err(Error::NotDrawnAs {
                encoding: Encoding::Polygon,
                kind: Kind::Points
            })
        );
    }

    #[test]
    fn points_with_z_and_multipolygons_as_lines() {
        let xyz = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let points = [Chunk {
            length: 2,
            offsets: vec![],
            coordinates: Coordinates::Interleaved {
                values: &xyz,
                size: 3,
                z: true,
            },
            valid: None,
        }];
        let read_points = read(Encoding::Point, &points, Kind::Points).unwrap();

        assert_eq!(read_points.positions, [1.0, 2.0, 4.0, 5.0]);
        assert_eq!(read_points.heights, Some(vec![3.0, 6.0]));
        assert_eq!(read_points.offsets, [vec![0, 1, 2]]);

        let square = [0.0; 8];
        let multipolygons = [Chunk {
            length: 1,
            offsets: vec![&[0, 2], &[0, 1, 2], &[0, 2, 4]],
            coordinates: Coordinates::Interleaved {
                values: &square,
                size: 2,
                z: false,
            },
            valid: None,
        }];

        assert_eq!(
            read(Encoding::MultiPolygon, &multipolygons, Kind::Lines)
                .unwrap()
                .offsets,
            [vec![0, 2], vec![0, 2, 4]]
        );
    }

    #[test]
    fn the_geometry_field_by_its_extension_or_by_geoparquet() {
        let fields = [
            Field {
                name: "name",
                extension: None,
                metadata: None,
            },
            Field {
                name: "geom",
                extension: Some("geoarrow.multipolygon"),
                metadata: Some(r#"{"crs":{"id":{"authority":"EPSG","code":2154}}}"#),
            },
        ];
        let geo = r#"{"primary_column":"geometry","columns":{"geometry":{"encoding":"WKB","crs":"OGC:CRS84"}}}"#;

        assert_eq!(
            geometry_field(&fields, None),
            Ok(GeometryField {
                name: "geom".into(),
                encoding: ColumnEncoding::Native(Encoding::MultiPolygon),
                crs: Some("EPSG:2154".into()),
            })
        );
        assert_eq!(
            geometry_field(&fields[..1], Some(geo)),
            Ok(GeometryField {
                name: "geometry".into(),
                encoding: ColumnEncoding::Wkb,
                crs: Some("OGC:CRS84".into())
            })
        );
        assert_eq!(geometry_field(&fields[..1], None), Err(Error::NoGeometry));
    }

    #[test]
    fn a_wkb_column_with_a_null() {
        let mut point = vec![1];

        point.extend(1u32.to_le_bytes());
        point.extend([2.0f64, 48.0].iter().flat_map(|v| v.to_le_bytes()));

        let bytes = [point.clone(), point].concat();
        let chunks = [WkbChunk {
            offsets: &[0, 21, 21, 42],
            bytes: &bytes,
            valid: Some(&[true, false, true]),
        }];
        let geometry = read_wkb(&chunks, Kind::Points).unwrap();

        assert_eq!(geometry.offsets, [vec![0, 1, 1, 2]]);
        assert_eq!(geometry.positions, [2.0, 48.0, 2.0, 48.0]);
    }

    #[test]
    fn a_null_row_is_a_feature_without_geometry() {
        // A null point's child holds anything, usually 0, 0
        let points = [Chunk {
            length: 3,
            offsets: vec![],
            coordinates: Coordinates::Interleaved {
                values: &[1.0, 2.0, 0.0, 0.0, 3.0, 4.0],
                size: 2,
                z: false,
            },
            valid: Some(&[true, false, true]),
        }];
        let read_points = read(Encoding::Point, &points, Kind::Points).unwrap();

        assert_eq!(read_points.offsets, [vec![0, 1, 1, 2]]);
        assert_eq!(read_points.positions, [1.0, 2.0, 3.0, 4.0]);

        // Arrow's columnar format lets a null list span values (Variable-size List Layout)
        let polygons = [Chunk {
            length: 2,
            offsets: vec![&[0, 1, 2], &[0, 4, 8]],
            coordinates: Coordinates::Separated {
                x: &[0.0, 0.0, 0.0, 0.0, 5.0, 6.0, 6.0, 5.0],
                y: &[0.0, 0.0, 0.0, 0.0, 5.0, 5.0, 6.0, 5.0],
                z: None,
            },
            valid: Some(&[false, true]),
        }];
        let read_polygons = read(Encoding::Polygon, &polygons, Kind::Polygons).unwrap();

        assert_eq!(read_polygons.offsets, [vec![0, 0, 1], vec![0, 1], vec![0, 4]]);
        assert_eq!(read_polygons.positions, [5.0, 5.0, 6.0, 5.0, 6.0, 6.0, 5.0, 5.0]);
    }

    #[test]
    fn a_crs_without_a_code_is_an_error_not_degrees() {
        let field = |metadata: &'static str| {
            let fields = [Field {
                name: "geom",
                extension: Some("geoarrow.point"),
                metadata: Some(metadata),
            }];

            geometry_field(&fields, None).map(|f| f.crs)
        };

        assert_eq!(field(r#"{"crs":null}"#), Ok(None));
        assert_eq!(field("{}"), Ok(None));
        assert_eq!(
            field(r#"{"crs":{"type":"CompoundCRS","name":"RGF93 v1 / Lambert-93 + NGF-IGN69"}}"#),
            Err(Error::Crs("RGF93 v1 / Lambert-93 + NGF-IGN69".to_owned()))
        );
    }

    /// The CRS read of a column whose PROJJSON is `crs`
    fn crs_of(crs: &str) -> Result<Option<String>, Error> {
        let metadata = format!(r#"{{"crs":{crs}}}"#);
        let fields = [Field {
            name: "geom",
            extension: Some("geoarrow.point"),
            metadata: Some(&metadata),
        }];

        geometry_field(&fields, None).map(|field| field.crs)
    }

    #[test]
    fn a_geographic_crs_without_a_code_is_degrees_on_a_datum_taken_as_wgs_84() {
        for datum in [
            r#""datum_ensemble":{"name":"World Geodetic System 1984 ensemble"}"#,
            r#""datum":{"name":"European Terrestrial Reference System 1989"}"#,
            r#""datum":{"name":"Reseau Geodesique Francais 1993 v1"}"#,
            r#""datum":{"name":"Unknown based on WGS 84 ellipsoid","prime_meridian":{"name":"Greenwich","longitude":0}}"#,
            r#""datum":{"name":"Unknown based on GRS 1980 ellipsoid"}"#,
            r#""datum":{"name":"D_WGS_1984"},"coordinate_system":{"axis":[{"unit":"degree"},{"unit":"degree"},{"unit":"metre"}]}"#,
        ] {
            let crs = format!(r#"{{"type":"GeographicCRS","name":"unknown",{datum}}}"#);

            assert_eq!(crs_of(&crs), Ok(None), "{datum}");
        }
    }

    #[test]
    fn a_crs_without_a_code_on_another_datum_meridian_or_unit_is_an_error() {
        for crs in [
            r#"{"type":"GeographicCRS","name":"unknown","datum":{"name":"European Datum 1950"}}"#,
            r#"{"type":"GeographicCRS","name":"unknown","datum":{"name":"Unknown based on Airy 1830 ellipsoid"}}"#,
            r#"{"type":"GeographicCRS","name":"unknown","datum":{"name":"Unknown based on GRS 1980 ellipsoid using towgs84=-199.87,74.79,246.62"}}"#,
            r#"{"type":"GeographicCRS","name":"unknown"}"#,
            r#"{"type":"GeographicCRS","name":"unknown","datum":{"name":"WGS 84","prime_meridian":{"longitude":2.33722917}}}"#,
            r#"{"type":"GeographicCRS","name":"unknown","datum":{"name":"WGS 84"},"coordinate_system":{"axis":[{"unit":{"name":"grad"}}]}}"#,
            r#"{"type":"ProjectedCRS","name":"unknown","base_crs":{"datum":{"name":"World Geodetic System 1984"}}}"#,
        ] {
            assert_eq!(crs_of(crs), Err(Error::Crs("unknown".to_owned())), "{crs}");
        }
    }
}
