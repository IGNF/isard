//! A Shapefile read into columns: its shapes (`.shp`: points, multipoints, lines, polygons, with their Z as the height,
//! M left out), the attributes of each record (`.dbf`, its texts in the encoding its `.cpg` names, else UTF-8 when they
//! read as such, else the code page its header names, else Windows-1252; the records marked deleted left out), the
//! parts given one by one or in a zip archive. Its rings made polygons: the outer ones clockwise, the holes
//! counter-clockwise, each hole in the outer ring holding it, written in GeoJSON's order. A kind takes what GeoJSON's
//! reader takes (`geojson`). The positions stay in the file's CRS: its `.prj` (`Parts::prj`) says which, read by the
//! layer.

use crate::features::geometry::Position;
use crate::features::{Features, FeaturesWriter, Kind, PropertyValue};
use crate::zip;

/// The parts of a Shapefile: its shapes, and as far as given its attributes, CRS and encoding
#[derive(Clone, Debug, Default)]
pub struct Parts {
    /// The `.shp`
    pub shp: Vec<u8>,
    /// The `.dbf`
    pub dbf: Option<Vec<u8>>,
    /// The `.prj`: its CRS's WKT
    pub prj: Option<String>,
    /// The `.cpg` (or `GeoServer`'s `.cst`): the attributes' encoding (`UTF-8`, `1252`, `ISO-8859-1`)
    pub cpg: Option<String>,
}

/// Where a Shapefile's parts are among a zip archive's entries (`zip::entries`): what `Parts::from_zip` inflates, or
/// the page with its own inflater (`DecompressionStream`, `bindings/features`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZipParts {
    /// The `.shp`'s entry
    pub shp: usize,
    /// The `.dbf`'s, if any
    pub dbf: Option<usize>,
    /// The `.prj`'s, if any
    pub prj: Option<usize>,
    /// The `.cpg`, else the `.cst`
    pub cpg: Option<usize>,
}

impl ZipParts {
    /// The parts of the Shapefile of base name `name` among a zip archive's entries (any folder; default its first
    /// `.shp`)
    ///
    /// # Errors
    /// An archive without such a Shapefile
    pub fn find(entries: &[zip::Entry<'_>], name: Option<&str>) -> Result<Self, String> {
        let base_of = |entry: &str| entry.rsplit('/').next().unwrap_or(entry).to_owned();
        let shp = entries
            .iter()
            .position(|e| {
                e.name.to_lowercase().ends_with(".shp")
                    && name.is_none_or(|n| base_of(&e.name[..e.name.len() - 4]) == n)
            })
            .ok_or_else(|| {
                format!(
                    "no Shapefile{} in the archive",
                    name.map(|n| format!(" {n}")).unwrap_or_default()
                )
            })?;
        let base = &entries[shp].name[..entries[shp].name.len() - 4];
        let part = |extension: &str| {
            let wanted = format!("{base}.{extension}").to_lowercase();

            entries.iter().position(|e| e.name.to_lowercase() == wanted)
        };

        Ok(Self {
            shp,
            dbf: part("dbf"),
            prj: part("prj"),
            cpg: part("cpg").or_else(|| part("cst")),
        })
    }
}

impl Parts {
    /// The parts of the Shapefile of base name `name` in a zip archive (any folder; default its first `.shp`)
    ///
    /// # Errors
    /// What is not a zip archive, one without such a Shapefile, or a part that does not inflate
    pub fn from_zip(bytes: &[u8], name: Option<&str>) -> Result<Self, String> {
        let entries = zip::entries(bytes)?;
        let found = ZipParts::find(&entries, name)?;
        let part = |index: Option<usize>| -> Result<Option<Vec<u8>>, String> {
            index
                .map(|i| entries[i].bytes().map(std::borrow::Cow::into_owned))
                .transpose()
        };
        let text = |bytes: Option<Vec<u8>>| bytes.map(|b| String::from_utf8_lossy(&b).into_owned());

        Ok(Self {
            shp: entries[found.shp].bytes()?.into_owned(),
            dbf: part(found.dbf)?,
            prj: text(part(found.prj)?),
            cpg: text(part(found.cpg)?),
        })
    }
}

/// Whether the `.dbf`'s texts are read in the encoding a `.cpg` names (UTF-8, Windows-1252, Latin-1); another is
/// read as Latin-1 by the page, byte for byte, then decoded by its `TextDecoder` (`bindings/features`)
#[must_use]
pub fn reads_encoding(label: &str) -> bool {
    Encoding::named(label).is_some()
}

/// Windows-1252's characters for the bytes 0x80 to 0x9F (the rest are Latin-1's)
const WINDOWS_1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// DOS code page 437's characters for the bytes 0x80 to 0xFF
const CP437: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û',
    'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ', 'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡',
    '«', '»', '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐', '└', '┴', '┬', '├', '─',
    '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█',
    '▄', '▌', '▐', '▀', 'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩', '≡', '±', '≥',
    '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{a0}',
];

/// DOS code page 850's characters for the bytes 0x80 to 0xFF
const CP850: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û',
    'ù', 'ÿ', 'Ö', 'Ü', 'ø', '£', 'Ø', '×', 'ƒ', 'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '®', '¬', '½', '¼', '¡',
    '«', '»', '░', '▒', '▓', '│', '┤', 'Á', 'Â', 'À', '©', '╣', '║', '╗', '╝', '¢', '¥', '┐', '└', '┴', '┬', '├', '─',
    '┼', 'ã', 'Ã', '╚', '╔', '╩', '╦', '╠', '═', '╬', '¤', 'ð', 'Ð', 'Ê', 'Ë', 'È', 'ı', 'Í', 'Î', 'Ï', '┘', '┌', '█',
    '▄', '¦', 'Ì', '▀', 'Ó', 'ß', 'Ô', 'Ò', 'õ', 'Õ', 'µ', 'þ', 'Þ', 'Ú', 'Û', 'Ù', 'ý', 'Ý', '¯', '´', '\u{ad}', '±',
    '‗', '¾', '¶', '§', '÷', '¸', '°', '¨', '·', '¹', '³', '²', '■', '\u{a0}',
];

/// How a `.dbf`'s texts are encoded
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    Utf8,
    Windows1252,
    Latin1,
    Dos437,
    Dos850,
}

impl Encoding {
    /// The encoding a `.cpg` names; None for one not read here
    fn named(label: &str) -> Option<Self> {
        let label = label.trim().to_lowercase();
        let label = label.strip_prefix("ansi_").unwrap_or(&label);

        match label {
            "utf-8" | "utf8" | "65001" => Some(Self::Utf8),
            "1252" | "windows-1252" | "cp1252" => Some(Self::Windows1252),
            "iso-8859-1" | "iso8859-1" | "88591" | "8859_1" | "latin1" => Some(Self::Latin1),
            _ => None,
        }
    }

    /// The encoding of a `.dbf` without a `.cpg`: by the code page its header names (byte 29), DOS 437 or
    /// DOS 850 for the codes GDAL reads so (`GetEncodingFromLDIDNumber`), else Windows-1252: isard has no
    /// table of the other code pages GDAL knows
    fn of_code_page(byte: u8) -> Self {
        match byte {
            1 | 11 | 13 | 15 | 17 | 21 | 24 | 25 | 27 => Self::Dos437,
            2 | 10 | 14 | 16 | 18 | 20 | 22 | 26 | 29 | 37 | 55 => Self::Dos850,
            _ => Self::Windows1252,
        }
    }

    fn decode(self, bytes: &[u8]) -> String {
        let dos = |page: &[char; 128]| {
            bytes
                .iter()
                .map(|&b| match b {
                    0x80.. => page[usize::from(b - 0x80)],
                    _ => char::from(b),
                })
                .collect()
        };

        match self {
            Self::Dos437 => dos(&CP437),
            Self::Dos850 => dos(&CP850),
            Self::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
            Self::Latin1 => bytes.iter().map(|&b| char::from(b)).collect(),
            Self::Windows1252 => bytes
                .iter()
                .map(|&b| match b {
                    0x80..=0x9f => WINDOWS_1252[usize::from(b - 0x80)],
                    _ => char::from(b),
                })
                .collect(),
        }
    }
}

/// A field of a `.dbf`: its name as its bytes give it, type, where it starts in a record and its length
struct Field<'a> {
    name: &'a [u8],
    kind: u8,
    offset: usize,
    length: usize,
}

/// The attributes of a `.dbf` (dBase III and its kin), each record written into its feature by `write`
struct Dbf<'a> {
    bytes: &'a [u8],
    fields: Vec<Field<'a>>,
    /// The fields' names in the file's encoding
    names: Vec<String>,
    header: usize,
    record: usize,
    count: usize,
    encoding: Encoding,
}

impl<'a> Dbf<'a> {
    fn new(bytes: &'a [u8], cpg: Option<&str>) -> Option<Self> {
        let count = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
        let header = usize::from(u16::from_le_bytes(bytes.get(8..10)?.try_into().ok()?));
        let record = usize::from(u16::from_le_bytes(bytes.get(10..12)?.try_into().ok()?));
        let mut fields = Vec::new();
        let mut offset = 1;
        let mut at = 32;

        // A descriptor of 32 bytes a field, up to the mark that ends them or the end of a file cut short
        while at + 32 <= header
            && let Some(descriptor) = bytes.get(at..at + 32)
            && descriptor[0] != 0x0d
        {
            let name = &descriptor[..11];
            let name = &name[..name.iter().position(|&b| b == 0).unwrap_or(11)];
            let length = usize::from(descriptor[16]);

            fields.push(Field {
                name,
                kind: descriptor[11],
                offset,
                length,
            });
            offset += length;
            at += 32;
        }

        let records = bytes
            .get(header..header.saturating_add(count.saturating_mul(record)).min(bytes.len()))
            .unwrap_or_default();
        let encoding = cpg.and_then(Encoding::named).unwrap_or_else(|| {
            let reads_as_utf8 = |text: &[u8]| std::str::from_utf8(text).is_ok();

            if reads_as_utf8(records) && fields.iter().all(|field| reads_as_utf8(field.name)) {
                Encoding::Utf8
            } else {
                Encoding::of_code_page(bytes.get(29).copied().unwrap_or(0))
            }
        });

        Some(Self {
            bytes,
            names: fields.iter().map(|field| encoding.decode(field.name)).collect(),
            fields,
            header,
            record,
            count,
            encoding,
        })
    }

    /// Whether record `index` is marked deleted (dBase: its first byte a `*`)
    fn deleted(&self, index: usize) -> bool {
        let start = self.header.saturating_add(index.saturating_mul(self.record));

        index < self.count && self.bytes.get(start) == Some(&b'*')
    }

    /// Record `index`'s values written into the current feature
    fn write(&self, writer: &mut FeaturesWriter, index: usize) {
        if index >= self.count {
            return;
        }

        let start = self.header.saturating_add(index.saturating_mul(self.record));
        let record = self.bytes.get(start..).unwrap_or_default();

        for (field, name) in self.fields.iter().zip(&self.names) {
            let raw = record
                .get(field.offset..field.offset + field.length)
                .unwrap_or_default();
            let ascii = || Encoding::Latin1.decode(raw).trim().to_owned();
            let value = match field.kind {
                b'N' | b'F' => ascii().parse().map_or(PropertyValue::Null, PropertyValue::Number),
                b'I' => raw.try_into().map_or(PropertyValue::Null, |b| {
                    PropertyValue::Number(f64::from(i32::from_le_bytes(b)))
                }),
                b'L' => match ascii().to_uppercase().as_str() {
                    "T" | "Y" => PropertyValue::Bool(true),
                    "F" | "N" => PropertyValue::Bool(false),
                    _ => PropertyValue::Null,
                },
                b'D' => {
                    let d = ascii();

                    if d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit()) {
                        PropertyValue::Text(format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]))
                    } else {
                        PropertyValue::Null
                    }
                }
                _ => {
                    let text = self.encoding.decode(raw);
                    let text = text.trim_end_matches('\0').trim();

                    if text.is_empty() {
                        PropertyValue::Null
                    } else {
                        PropertyValue::Text(text.to_owned())
                    }
                }
            };

            writer.set(name.clone(), value);
        }
    }
}

/// Twice the signed area of a ring: positive counter-clockwise
fn area(ring: &[Position]) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(p, q)| p.0 * q.1 - q.0 * p.1)
        .sum()
}

/// Whether a point lies inside a ring (even-odd)
fn inside((x, y, _): Position, ring: &[Position]) -> bool {
    let mut odd = false;

    for (i, p) in ring.iter().enumerate() {
        let q = ring[(i + ring.len() - 1) % ring.len()];

        if (p.1 > y) != (q.1 > y) && x < (q.0 - p.0) * (y - p.1) / (q.1 - p.1) + p.0 {
            odd = !odd;
        }
    }

    odd
}

/// How far off a side a point still lies on it, as a part of the side's length: what rounding the coordinates of a point
/// put on a side moves it by (a micrometre over a kilometre)
const ON_EDGE: f64 = 1e-9;

/// Whether a point lies on a ring's edge
fn on_edge((x, y, _): Position, ring: &[Position]) -> bool {
    ring.windows(2).any(|edge| {
        let ((ax, ay, _), (bx, by, _)) = (edge[0], edge[1]);
        let (dx, dy) = (bx - ax, by - ay);
        let square = dx * dx + dy * dy;
        // Across the side and along it, both as parts of its length (times its square)
        let across = dx * (y - ay) - dy * (x - ax);
        let along = dx * (x - ax) + dy * (y - ay);

        across.abs() <= ON_EDGE * square && along >= -ON_EDGE * square && along <= (1.0 + ON_EDGE) * square
    })
}

/// The box round a ring
struct Extent {
    min: (f64, f64),
    max: (f64, f64),
}

impl Extent {
    fn of(ring: &[Position]) -> Self {
        let empty = Self {
            min: (f64::INFINITY, f64::INFINITY),
            max: (f64::NEG_INFINITY, f64::NEG_INFINITY),
        };

        ring.iter().fold(empty, |held, &(x, y, _)| Self {
            min: (held.min.0.min(x), held.min.1.min(y)),
            max: (held.max.0.max(x), held.max.1.max(y)),
        })
    }

    /// Whether two boxes have a point in common
    fn meets(&self, other: &Self) -> bool {
        self.min.0 <= other.max.0 && other.min.0 <= self.max.0 && self.min.1 <= other.max.1 && other.min.1 <= self.max.1
    }
}

/// Whether a ring holds a hole: the hole's first point off the ring's edge says it, or the middle of its first side
/// when they all touch it
fn holds(ring: &[Position], hole: &[Position]) -> bool {
    let middle = (
        f64::midpoint(hole[0].0, hole[1].0),
        f64::midpoint(hole[0].1, hole[1].1),
        None,
    );

    inside(
        hole.iter().copied().find(|&p| !on_edge(p, ring)).unwrap_or(middle),
        ring,
    )
}

/// A Shapefile's rings as polygons, in GeoJSON's order (outer rings counter-clockwise)
///
/// Holes are looked for in every outer ring: their boxes compared first spare most of the walks along the rings
fn polygons(rings: Vec<Vec<Position>>) -> Vec<Vec<Vec<Position>>> {
    let mut outers: Vec<Vec<Vec<Position>>> = Vec::new();
    let mut holes = Vec::new();

    for mut ring in rings.into_iter().filter(|r| r.len() >= 4) {
        let outer = area(&ring) <= 0.0;

        ring.reverse();
        if outer {
            outers.push(vec![ring]);
        } else {
            holes.push(ring);
        }
    }

    if holes.is_empty() {
        return outers;
    }

    // The smallest outer ring first: the hole of an island in a lake is the island's, not the land's round the lake
    let boxes: Vec<Extent> = outers.iter().map(|polygon| Extent::of(&polygon[0])).collect();
    let mut by_area: Vec<usize> = (0..outers.len()).collect();

    by_area.sort_by_cached_key(|&i| area(&outers[i][0]).abs().to_bits());
    for mut hole in holes {
        let around = Extent::of(&hole);
        let held = by_area
            .iter()
            .find(|&&i| boxes[i].meets(&around) && holds(&outers[i][0], &hole));

        if let Some(&held) = held {
            outers[held].push(hole);
        } else {
            // A hole in no outer ring: a ring of its own, wound the other way by its writer
            hole.reverse();
            outers.push(vec![hole]);
        }
    }

    outers
}

/// A number under it stands for no data (ESRI Shapefile Technical Description, "Numeric Types"). The description says
/// only measures use it; it is applied to Z too, no height being that low in any unit
const NO_DATA: f64 = -1e38;
/// The Z written for a point that has none: -1000 by the IGN in its BD TOPO, -9999 the no-data of ESRI's
/// ASCII grids (`NODATA_value`, -9999 by default), found in files made from them. GDAL gives both as altitudes; isard
/// would draw them there. A true Z of exactly -1000 or -9999 is lost with them
const NO_Z: [f64; 2] = [-1000.0, -9999.0];

/// The `.shp`'s numbers, little-endian, those past its end NaN
struct Shp<'a>(&'a [u8]);

impl Shp<'_> {
    fn f64(&self, at: usize) -> f64 {
        self.0
            .get(at..at + 8)
            .and_then(|b| b.try_into().ok())
            .map_or(f64::NAN, f64::from_le_bytes)
    }

    fn i32(&self, at: usize) -> i32 {
        self.0
            .get(at..at + 4)
            .and_then(|b| b.try_into().ok())
            .map_or(0, i32::from_le_bytes)
    }

    fn i32_big(&self, at: usize) -> i32 {
        self.0
            .get(at..at + 4)
            .and_then(|b| b.try_into().ok())
            .map_or(0, i32::from_be_bytes)
    }

    /// Position `k` of a shape whose points start at `points` and Z values at `heights` (None without Z). A Z that
    /// stands for none (`NO_DATA`, `NO_Z`) is none. Every other one is kept: the file does not say the unit of Z, so a low
    /// number may be a depth in feet or a deep borehole
    fn position(&self, points: usize, heights: Option<usize>, k: usize) -> Position {
        let z = heights
            .map(|at| self.f64(at + 8 * k))
            .filter(|&z| z >= NO_DATA && !NO_Z.contains(&z));

        (self.f64(points + 16 * k), self.f64(points + 16 * k + 8), z)
    }

    /// The shape of the record whose content goes from `at` to `end`, written into the current feature; nothing for one
    /// whose counts say more than it holds, or whose parts are not in order
    fn write(&self, writer: &mut FeaturesWriter, (at, end): (usize, usize)) {
        let kind = self.i32(at);
        let with_z = (11..=18).contains(&kind);
        let geometry = &mut writer.geometry;
        let left = |from: usize| end.saturating_sub(from);
        let count = |at: usize| usize::try_from(self.i32(at)).unwrap_or(0);

        match kind {
            1 | 11 | 21 => geometry.write_point(self.position(at + 4, with_z.then_some(at + 20), 0)),
            8 | 18 | 28 => {
                let n = count(at + 36);

                if n > left(at + 40) / 16 {
                    return;
                }

                let heights = with_z.then_some(at + 40 + 16 * n + 16);

                for k in 0..n {
                    geometry.write_point(self.position(at + 40, heights, k));
                }
            }
            3 | 13 | 23 | 5 | 15 | 25 => {
                let (parts, n) = (count(at + 36), count(at + 40));

                if parts > left(at + 44) / 4 || n > left(at + 44 + 4 * parts) / 16 {
                    return;
                }

                let points = at + 44 + 4 * parts;
                let heights = with_z.then_some(points + 16 * n + 16);
                let starts: Vec<usize> = (0..parts).map(|i| count(at + 44 + 4 * i)).collect();

                if !starts.is_sorted() {
                    return;
                }

                let lines: Vec<Vec<Position>> = starts
                    .iter()
                    .enumerate()
                    .map(|(i, &start)| {
                        let end = starts.get(i + 1).copied().unwrap_or(n).min(n);

                        (start.min(end)..end)
                            .map(|k| self.position(points, heights, k))
                            .collect()
                    })
                    .collect();

                if kind % 10 == 3 {
                    for line in &lines {
                        geometry.write_line(line);
                    }
                } else {
                    for polygon in polygons(lines) {
                        geometry.write_polygon(&polygon);
                    }
                }
            }
            _ => {}
        }
    }
}

/// A Shapefile's parts in columns, its geometry read in one kind; its CRS is its `.prj`'s, read by the layer
///
/// # Errors
/// When the `.shp` is not a Shapefile's
pub fn read(parts: &Parts, kind: Kind) -> Result<Features, String> {
    let shp = Shp(&parts.shp);

    if parts.shp.len() < 100 || shp.i32_big(0) != 9994 {
        return Err("not a Shapefile".to_owned());
    }

    let dbf = parts.dbf.as_deref().and_then(|d| Dbf::new(d, parts.cpg.as_deref()));
    let mut writer = FeaturesWriter::new(kind);
    let mut at = 100;
    let mut index = 0;

    while at + 8 <= parts.shp.len() {
        let length = usize::try_from(shp.i32_big(at + 4)).unwrap_or(0).saturating_mul(2);

        let end = at.saturating_add(length).saturating_add(8);

        // A record marked deleted is left out with its shape, as GDAL does
        if !dbf.as_ref().is_some_and(|dbf| dbf.deleted(index)) {
            writer.feature();
            if let Some(dbf) = &dbf {
                dbf.write(&mut writer, index);
            }
            shp.write(&mut writer, (at + 8, end.min(parts.shp.len())));
        }
        at = end;
        index += 1;
    }

    Ok(writer.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dbf_of_a_dos_code_page_is_read_in_it() {
        // GDAL's table (`GetEncodingFromLDIDNumber`, `ogrshapelayer.cpp`): the codes of 437, then of 850
        for byte in [1, 11, 13, 15, 17, 21, 24, 25, 27] {
            assert_eq!(Encoding::of_code_page(byte), Encoding::Dos437, "{byte}");
        }
        for byte in [2, 10, 14, 16, 18, 20, 22, 26, 29, 37, 55] {
            assert_eq!(Encoding::of_code_page(byte), Encoding::Dos850, "{byte}");
        }
        for byte in [0, 3, 88, 89] {
            assert_eq!(Encoding::of_code_page(byte), Encoding::Windows1252, "{byte}");
        }
    }

    #[test]
    fn a_hole_goes_into_the_outer_ring_holding_it() {
        let square = |size: f64, clockwise: bool| {
            let mut ring = [
                (0.0, 0.0, None),
                (size, 0.0, None),
                (size, size, None),
                (0.0, size, None),
                (0.0, 0.0, None),
            ];

            if clockwise {
                ring.reverse();
            }
            ring.iter()
                .map(|&(x, y, z)| {
                    (
                        x + if clockwise { 0.0 } else { 1.0 },
                        y + if clockwise { 0.0 } else { 1.0 },
                        z,
                    )
                })
                .collect()
        };
        let made = polygons(vec![square(10.0, true), square(2.0, false)]);

        assert_eq!(made.len(), 1);
        assert_eq!(made[0].len(), 2);
        assert!(area(&made[0][0]) > 0.0);
    }

    /// A `.dbf` of one text field and its records (each its mark, then its text on 8 bytes)
    fn dbf(name: &[u8], code_page: u8, records: &[(u8, &[u8; 8])]) -> Vec<u8> {
        let mut out = vec![0; 65];

        out[4..8].copy_from_slice(&(records.len() as u32).to_le_bytes());
        out[8..10].copy_from_slice(&65_u16.to_le_bytes());
        out[10..12].copy_from_slice(&9_u16.to_le_bytes());
        out[29] = code_page;
        out[32..32 + name.len()].copy_from_slice(name);
        out[43] = b'C';
        out[48] = 8;
        out[64] = 0x0d;
        for (mark, text) in records {
            out.push(*mark);
            out.extend_from_slice(*text);
        }

        out
    }

    /// A `.shp` of points, one a record
    fn points(xs: &[f64]) -> Vec<u8> {
        let mut out = vec![0; 100];

        out[..4].copy_from_slice(&9994_i32.to_be_bytes());
        for (i, x) in xs.iter().enumerate() {
            out.extend((i as i32 + 1).to_be_bytes());
            out.extend(10_i32.to_be_bytes());
            out.extend(1_i32.to_le_bytes());
            out.extend(x.to_le_bytes());
            out.extend(48.0_f64.to_le_bytes());
        }

        out
    }

    #[test]
    fn a_record_marked_deleted_is_left_out_with_its_shape() {
        let parts = Parts {
            shp: points(&[1.0, 2.0]),
            dbf: Some(dbf(b"NOM", 0, &[(b'*', b"ancien  "), (b' ', b"nouveau ")])),
            ..Parts::default()
        };
        let read = read(&parts, Kind::Points).unwrap();

        assert_eq!(read.geometry.positions, [2.0, 48.0]);
        assert_eq!(
            read.attributes.value("NOM", 0),
            PropertyValue::Text("nouveau".to_owned())
        );
    }

    #[test]
    fn names_and_texts_follow_the_cpg_else_the_header_s_code_page() {
        let value = |name: &[u8], text: &[u8; 8], page: u8, cpg: Option<&str>, asked: &str| {
            let parts = Parts {
                shp: points(&[1.0]),
                dbf: Some(dbf(name, page, &[(b' ', text)])),
                cpg: cpg.map(str::to_owned),
                ..Parts::default()
            };

            read(&parts, Kind::Points).unwrap().attributes.value(asked, 0)
        };
        let etienne = PropertyValue::Text("Étienne".to_owned());

        assert_eq!(value(b"NOM", b"\x90tienne ", 2, None, "NOM"), etienne);
        assert_eq!(
            value("Numéro".as_bytes(), b"\xc3\x89tienne", 0, Some("UTF-8"), "Numéro"),
            etienne
        );
        assert_eq!(value(b"Num\xe9ro", b"\xc9tienne ", 0x57, None, "Numéro"), etienne);
    }

    #[test]
    fn texts_in_windows_1252_when_they_are_not_utf8() {
        assert_eq!(
            Encoding::Windows1252.decode(b"Saint-\xc9tienne \x80"),
            "Saint-Étienne €"
        );
        assert_eq!(Encoding::named("ANSI_1252"), Some(Encoding::Windows1252));
    }

    /// A square from (`from`, `from`) of side `size`, clockwise (an outer ring) or not (a hole)
    fn square(from: f64, size: f64, clockwise: bool) -> Vec<Position> {
        let mut ring: Vec<Position> = [(0.0, 0.0), (size, 0.0), (size, size), (0.0, size), (0.0, 0.0)]
            .iter()
            .map(|&(x, y)| (from + x, from + y, None))
            .collect();

        if clockwise {
            ring.reverse();
        }
        ring
    }

    #[test]
    fn the_hole_of_an_island_in_a_lake_is_the_island_s() {
        let made = polygons(vec![
            square(0.0, 100.0, true),
            square(10.0, 80.0, false),
            square(40.0, 20.0, true),
            square(45.0, 5.0, false),
        ]);

        assert_eq!(made.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2]);
        assert!(made[1][1].iter().all(|p| p.0 >= 45.0 && p.0 <= 50.0));
    }

    #[test]
    fn each_hole_of_many_islands_goes_into_its_own() {
        let islands = (0..50).map(|i| f64::from(i) * 20.0);
        let rings = islands
            .flat_map(|from| [square(from, 10.0, true), square(from + 4.0, 2.0, false)])
            .collect();

        let made = polygons(rings);

        assert_eq!(made.len(), 50);
        for polygon in made {
            let [island, hole] = &polygon[..] else {
                panic!("an island of {} rings", polygon.len());
            };

            assert!(inside(hole[0], island));
        }
    }

    #[test]
    fn a_hole_touching_its_ring_s_edge_is_still_in_it() {
        // Its first point, then every one, on the outer ring's edge
        let corner = vec![(10.0, 5.0, None), (5.0, 8.0, None), (5.0, 2.0, None), (10.0, 5.0, None)];
        let diamond = [(5.0, 0.0), (10.0, 5.0), (5.0, 10.0), (0.0, 5.0), (5.0, 0.0)]
            .map(|(x, y)| (x, y, None))
            .to_vec();

        for hole in [corner, diamond] {
            assert!(area(&hole) > 0.0);
            assert_eq!(polygons(vec![square(0.0, 10.0, true), hole])[0].len(), 2);
        }
    }

    /// A `.shp` of one record of a content
    fn shp(content: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0; 100];

        bytes[..4].copy_from_slice(&9994i32.to_be_bytes());
        bytes.extend(1i32.to_be_bytes());
        bytes.extend((content.len() as i32 / 2).to_be_bytes());
        bytes.extend(content);
        bytes
    }

    fn read_shp(content: &[u8], kind: Kind) -> crate::features::Geometry {
        let parts = Parts {
            shp: shp(content),
            ..Parts::default()
        };

        read(&parts, kind).unwrap().geometry
    }

    #[test]
    fn low_heights_are_kept_and_the_no_data_left_out() {
        let height = |z: f64| {
            let mut content = 11i32.to_le_bytes().to_vec();

            content.extend([2.0, 48.0, z, 0.0].iter().flat_map(|v: &f64| v.to_le_bytes()));
            read_shp(&content, Kind::Points).heights
        };

        // Depths of the sea in metres, its deepest in feet
        for low in [-4300.0, -9998.5, -10_935.0, -35_876.0] {
            assert_eq!(height(low), Some(vec![low]));
        }
        for no_data in [-1000.0, -9999.0, -1.7e308] {
            assert_eq!(height(no_data), None, "{no_data}");
        }
    }

    #[test]
    fn a_shape_whose_counts_pass_its_record_has_no_geometry() {
        let line = |parts: i32, points: i32, starts: &[i32]| {
            let mut content = 3i32.to_le_bytes().to_vec();

            content.extend([0; 32]);
            content.extend(parts.to_le_bytes());
            content.extend(points.to_le_bytes());
            content.extend(starts.iter().flat_map(|s| s.to_le_bytes()));
            content.extend([0.0, 0.0, 1.0, 1.0].iter().flat_map(|v: &f64| v.to_le_bytes()));
            read_shp(&content, Kind::Lines).offsets
        };

        assert_eq!(line(1, 2, &[0]), [vec![0, 1], vec![0, 2]]);
        for (parts, points, starts) in [(1, i32::MAX, &[0][..]), (i32::MAX, 2, &[0]), (2, 2, &[2, 0])] {
            assert_eq!(line(parts, points, starts), [vec![0, 0], vec![0]], "{parts} {points}");
        }

        let mut multipoint = 8i32.to_le_bytes().to_vec();

        multipoint.extend([0; 32]);
        multipoint.extend(i32::MAX.to_le_bytes());
        assert_eq!(read_shp(&multipoint, Kind::Points).offsets, [vec![0, 0]]);
    }

    #[test]
    fn a_dbf_cut_before_its_code_page_is_read_as_windows_1252() {
        // Its records announced at its 12th byte, not UTF-8 from its first
        let cut = [0xff, 0, 0, 0, 1, 0, 0, 0, 0, 0, 12, 0];
        let table = Dbf::new(&cut, None).expect("a header");

        assert_eq!(table.encoding.decode(&[0xe9]), "é");
        assert_eq!(table.names, [""; 0]);
    }

    #[test]
    fn a_dbf_cut_inside_its_fields_is_read_up_to_there() {
        let mut dbf = vec![0; 32];

        dbf[4..8].copy_from_slice(&1u32.to_le_bytes());
        dbf[8..10].copy_from_slice(&(32u16 + 3 * 32 + 1).to_le_bytes());
        dbf[10..12].copy_from_slice(&11u16.to_le_bytes());
        dbf.extend(b"NAME\0\0\0\0\0\0\0C\0\0\0\0\x0a");
        dbf.resize(64, 0);
        dbf.extend(b"POP");

        let read = Dbf::new(&dbf, None).unwrap();

        assert_eq!(read.fields.iter().map(|f| f.name).collect::<Vec<_>>(), [b"NAME"]);
    }
}
