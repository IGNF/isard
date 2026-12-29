//! Domain · lidar — Potree 2.0 read: its metadata, its hierarchy chunks and its nodes' points; does not know how the
//! octree is traversed or drawn. An octree in three files, `metadata.json`, `hierarchy.bin` and `octree.bin`, as COPC's
//! in one. Its metadata (the cube, the spacing, the attributes, the encoding) gives the same `Info` as a COPC file's;
//! the chunks of its hierarchy (22 bytes a node, breadth first from the chunk's root, a proxy node pointing to a chunk
//! of its own) the same entries as COPC's pages, read by ranges of `hierarchy.bin`; each node's points a range of
//! `octree.bin`, decoded in the workers (`decode`): interleaved records (`DEFAULT`), or attribute after attribute, the
//! positions and colors as Morton codes, compressed by Brotli (`BROTLI`).

use crate::lidar::copc::{Entry, Info, Key, Page};
use crate::lidar::json::{cube_side, numbers};
use crate::lidar::points::{MAX_POINTS, color_shift};
use isard_graphic_engine::renderer::meshes::vertices::points::Attributes;
use serde_json::Value;

/// What a point attribute is to the vertices
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// x, y, z (int32 in `DEFAULT`, a Morton code of 16 bytes in `BROTLI`)
    Position,
    /// Its return's intensity (u16)
    Intensity,
    /// Its return number (u8)
    ReturnNumber,
    /// Its number of returns (u8)
    NumberOfReturns,
    /// Its ASPRS class (u8)
    Classification,
    /// Red, green, blue (u16 each in `DEFAULT`, a Morton code of 8 bytes in `BROTLI`)
    Rgb,
    /// Another, skipped
    Other,
}

impl Kind {
    fn of(name: &str) -> Self {
        match name {
            "position" => Self::Position,
            "intensity" => Self::Intensity,
            "return number" => Self::ReturnNumber,
            "number of returns" => Self::NumberOfReturns,
            "classification" => Self::Classification,
            "rgb" | "rgba" | "RGBA" => Self::Rgb,
            _ => Self::Other,
        }
    }

    /// Its code in the numbers the workers get
    fn code(self) -> f64 {
        match self {
            Self::Position => 0.0,
            Self::Intensity => 1.0,
            Self::ReturnNumber => 2.0,
            Self::NumberOfReturns => 3.0,
            Self::Classification => 4.0,
            Self::Rgb => 5.0,
            Self::Other => 9.0,
        }
    }

    fn from_code(code: f64) -> Self {
        match code as u8 {
            0 => Self::Position,
            1 => Self::Intensity,
            2 => Self::ReturnNumber,
            3 => Self::NumberOfReturns,
            4 => Self::Classification,
            5 => Self::Rgb,
            _ => Self::Other,
        }
    }
}

/// How a node's points are stored: its attributes in order (kind and bytes a point), the encoding, scale and offset
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// The attributes in their order: kind, bytes a point (as `DEFAULT` stores it)
    pub attributes: Vec<(Kind, usize)>,
    /// `BROTLI`: compressed, attribute after attribute, positions and colors as Morton codes
    pub brotli: bool,
    /// x, y, z = the stored integer × scale + offset (CRS units)
    pub scale: [f64; 3],
    /// See `scale`
    pub offset: [f64; 3],
}

impl Layout {
    /// The layout in the numbers the workers get: the encoding, scale, offset, then each attribute's kind and bytes
    #[must_use]
    pub fn numbers(&self) -> Vec<f64> {
        let mut out = vec![f64::from(u8::from(self.brotli))];

        out.extend(self.scale);
        out.extend(self.offset);
        for &(kind, size) in &self.attributes {
            out.extend([kind.code(), size as f64]);
        }

        out
    }

    /// The layout of `numbers` (`Layout::numbers`)
    ///
    /// # Errors
    ///
    /// "bad Potree layout" for numbers that are not one, plus six finite ones, plus pairs of kind and size, or
    /// positions in another size than three int32
    pub fn parse(numbers: &[f64]) -> Result<Self, String> {
        let bad = || "bad Potree layout".to_owned();
        let (head, pairs) = numbers.split_at_checked(7).ok_or_else(bad)?;

        if !numbers.iter().all(|v| v.is_finite()) || !pairs.len().is_multiple_of(2) {
            return Err(bad());
        }

        let attributes = pairs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[kind, size]| (Kind::from_code(*kind), *size as usize))
            .collect::<Vec<_>>();

        if attributes
            .iter()
            .any(|&(kind, size)| size == 0 || size > 64 || (kind == Kind::Position && size != 12))
        {
            return Err(bad());
        }

        Ok(Self {
            attributes,
            brotli: head[0] != 0.0,
            scale: [head[1], head[2], head[3]],
            offset: [head[4], head[5], head[6]],
        })
    }

    /// Bytes of a point as `DEFAULT` stores it
    fn record(&self) -> usize {
        self.attributes.iter().map(|&(_, size)| size).sum()
    }
}

/// What the reader keeps of a `metadata.json`
#[derive(Clone, Debug, PartialEq)]
pub struct Potree {
    /// The octree's cube and spacing, as COPC's (its root page: the first chunk of `hierarchy.bin`)
    pub info: Info,
    /// How its nodes' points are stored
    pub layout: Layout,
    /// Its CRS: the projection it gives (proj4), None without
    pub crs: Option<String>,
    /// Points of the whole cloud
    pub points: u64,
    /// The lowest and highest altitudes of its points (those of its `position` attribute, else the cube's)
    pub altitudes: [f64; 2],
    /// Its points have colors
    pub colors: bool,
}

/// The metadata of a Potree 2.0 cloud (`metadata.json`)
///
/// # Errors
///
/// Errors on what is not JSON or not Potree 2, a bounding box that is not a cube, no position attribute, an
/// encoding other than `DEFAULT` and `BROTLI`
pub fn parse(bytes: &[u8]) -> Result<Potree, String> {
    let json: Value = serde_json::from_slice(bytes).map_err(|e| format!("metadata.json: {e}"))?;

    if !json["version"].as_str().is_some_and(|v| v.starts_with("2.")) {
        return Err("metadata.json: Potree 2 is read here (1.x: its cloud.js)".into());
    }

    let min = numbers::<3>(&json["boundingBox"]["min"]).ok_or("metadata.json without its bounding box")?;
    let max = numbers::<3>(&json["boundingBox"]["max"]).ok_or("metadata.json without its bounding box")?;
    let side = cube_side(min, max).ok_or("metadata.json's bounding box is not a cube")?;

    let brotli = match json["encoding"].as_str() {
        Some("BROTLI") => true,
        Some("DEFAULT") | None => false,
        Some(other) => return Err(format!("Potree nodes encoded as {other}: DEFAULT and BROTLI are read")),
    };
    let described = json["attributes"]
        .as_array()
        .ok_or("metadata.json without its attributes")?;
    // The positions' own range, tighter than the octree's cube (which a flat cloud fills at its bottom only)
    let position = described.iter().find(|a| a["name"].as_str() == Some("position"));
    let altitudes = position
        .and_then(|a| Some([numbers::<3>(&a["min"])?[2], numbers::<3>(&a["max"])?[2]]))
        .filter(|[low, high]| low <= high)
        .unwrap_or([min[2], max[2]]);
    let attributes: Vec<(Kind, usize)> = described
        .iter()
        .map(|a| {
            let bytes = a["size"]
                .as_u64()
                .and_then(|s| usize::try_from(s).ok())
                .filter(|s| (1..=64).contains(s));

            bytes
                .map(|size| (Kind::of(a["name"].as_str().unwrap_or("")), size))
                .ok_or_else(|| "a Potree attribute without its size".to_owned())
        })
        .collect::<Result<_, _>>()?;

    if !attributes
        .iter()
        .any(|&(kind, size)| kind == Kind::Position && size == 12)
    {
        return Err("metadata.json without positions".into());
    }

    let first = json["hierarchy"]["firstChunkSize"]
        .as_u64()
        .filter(|s| *s > 0)
        .ok_or("metadata.json without its hierarchy's first chunk")?;
    let spacing = json["spacing"]
        .as_f64()
        .filter(|s| *s > 0.0)
        .ok_or("metadata.json without its spacing")?;

    Ok(Potree {
        info: Info {
            center: [0, 1, 2].map(|i| f64::midpoint(min[i], max[i])),
            halfsize: side / 2.0,
            spacing,
            root_page: Page { offset: 0, size: first },
        },
        colors: attributes.iter().any(|&(kind, _)| kind == Kind::Rgb),
        layout: Layout {
            attributes,
            brotli,
            scale: numbers::<3>(&json["scale"]).ok_or("metadata.json without its scale")?,
            offset: numbers::<3>(&json["offset"]).ok_or("metadata.json without its offset")?,
        },
        crs: json["projection"]
            .as_str()
            .filter(|p| !p.trim().is_empty())
            .map(str::to_owned),
        points: json["points"].as_u64().unwrap_or(0),
        altitudes,
    })
}

/// The type of a node whose children are in a chunk of their own (`PotreeConverter`'s `HierarchyBuilder`)
const PROXY: u8 = 2;
/// Bytes of a node in a hierarchy chunk
const NODE: usize = 22;

/// The entries of a hierarchy chunk whose first node is `root`: each node's range in `octree.bin` and its point count,
/// a proxy node (type 2) its chunk of its own (count -1, its range in `hierarchy.bin`); the children of a node follow
/// breadth first, those of its child mask's bits (x the bit 4, y 2, z 1); the children named by its last nodes lie in
/// other chunks
///
/// # Errors
///
/// Errors on a chunk that is not a whole number of nodes, or deeper than `copc::MAX_DEPTH`
pub fn parse_hierarchy(bytes: &[u8], root: Key) -> Result<Vec<Entry>, String> {
    if !bytes.len().is_multiple_of(NODE) {
        return Err("a Potree hierarchy chunk of a wrong size".into());
    }

    let count = bytes.len() / NODE;
    let mut keys = Vec::with_capacity(count);
    let mut entries = Vec::with_capacity(count);

    keys.push(root);
    for (i, node) in bytes.as_chunks::<NODE>().0.iter().enumerate() {
        let key = *keys
            .get(i)
            .ok_or("a Potree hierarchy chunk naming nodes it does not hold")?;
        let (kind, mask) = (node[0], node[1]);
        let points = u32::from_le_bytes([node[2], node[3], node[4], node[5]]);
        let offset = u64::from_le_bytes(node[6..14].try_into().unwrap_or_default());
        let size = u64::from_le_bytes(node[14..22].try_into().unwrap_or_default());

        // A proxy's children are listed in its own chunk, not in this one (Potree's `OctreeLoader`)
        if kind != PROXY {
            for child in 0..8u32 {
                if mask & (1 << child) != 0 {
                    keys.push(key.child(child).ok_or("a Potree hierarchy too deep")?);
                }
            }
        }

        entries.push(Entry {
            key,
            offset,
            size: u32::try_from(size).map_err(|_| "a Potree node too large")?,
            count: if kind == PROXY {
                -1
            } else {
                i32::try_from(points).map_err(|_| "a Potree node of too many points")?
            },
        });
    }

    Ok(entries)
}

/// The bits of a color's Morton code (three axes of 16 bits) that no color of 8 bits has
const WIDE_COLOR: u64 = 0xffff_ff00_0000;

/// The bits of one axis of a Morton code (every third bit from `axis`), on 16 bits
fn morton_axis(code: u64, axis: u32) -> u32 {
    (0..16).fold(0, |out, k| out | ((((code >> (3 * k + axis)) & 1) as u32) << k))
}

/// A color of three u16
fn wide_color(b: &[u8]) -> [u16; 3] {
    [0, 2, 4].map(|at| u16::from_le_bytes([b[at], b[at + 1]]))
}

/// Whether one of the 16-bit colors of a node's `count` records is past 8 bits (`color_shift`), read up to the first
/// that is; false without such colors
fn has_wide_colors(records: &[u8], layout: &Layout, count: usize) -> bool {
    let mut start = 0;
    let at = layout.attributes.iter().find_map(|&(kind, size)| {
        let at = start;

        start += size;
        (kind == Kind::Rgb && size >= 6).then_some(at)
    });

    at.is_some_and(|at| {
        records
            .chunks_exact(layout.record())
            .take(count)
            .any(|record| wide_color(&record[at..]).iter().any(|&v| v > 255))
    })
}

/// A point decoded: its position (CRS units) and its attributes
type DecodedPoint = ([f64; 3], Attributes);

/// The positions (CRS units) and attributes of a node's `count` points, as its layout stores them (a node of
/// `BROTLI` decompressed first, its output held to what `count` points take)
///
/// # Errors
///
/// Errors when `count` is past `MAX_POINTS`, the bytes do not decompress, or are shorter than `count` points
pub fn decode(bytes: &[u8], layout: &Layout, count: usize) -> Result<Vec<DecodedPoint>, String> {
    if count > MAX_POINTS {
        return Err(format!("a Potree node of {count} points: more than {MAX_POINTS}"));
    }

    let white = Attributes {
        rgb: [255; 3],
        ..Attributes::default()
    };
    let mut points = vec![([0.0; 3], white); count];

    if layout.brotli {
        decode_brotli(bytes, layout, &mut points)?;
    } else {
        decode_records(bytes, layout, &mut points)?;
    }

    Ok(points)
}

fn too_short() -> String {
    "a Potree node shorter than its points".to_owned()
}

/// A position from its three integers, by the layout's scale and offset
fn position_of(layout: &Layout, integers: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|axis| integers[axis] * layout.scale[axis] + layout.offset[axis])
}

/// A value stored as it is into a point: every attribute but the position and the color
fn set_attribute(point: &mut DecodedPoint, kind: Kind, bytes: &[u8]) {
    let attributes = &mut point.1;

    match kind {
        Kind::Intensity => attributes.intensity = u16::from_le_bytes([bytes[0], bytes.get(1).copied().unwrap_or(0)]),
        Kind::ReturnNumber => attributes.returns[0] = bytes[0],
        Kind::NumberOfReturns => attributes.returns[1] = bytes[0],
        Kind::Classification => attributes.class = bytes[0],
        _ => {}
    }
}

/// The points of a node stored one record after the other
fn decode_records(bytes: &[u8], layout: &Layout, points: &mut [DecodedPoint]) -> Result<(), String> {
    let record = layout.record();

    if bytes.len() < points.len().checked_mul(record).ok_or_else(too_short)? {
        return Err(too_short());
    }

    let shift = color_shift(!has_wide_colors(bytes, layout, points.len()));

    for (i, point) in points.iter_mut().enumerate() {
        let mut at = i * record;

        for &(kind, size) in &layout.attributes {
            let b = &bytes[at..at + size];

            match kind {
                Kind::Position => {
                    let integers =
                        [0, 4, 8].map(|o| f64::from(i32::from_le_bytes(b[o..o + 4].try_into().unwrap_or_default())));

                    point.0 = position_of(layout, integers);
                }
                // Potree 1.x's COLOR_PACKED: red, green, blue, alpha (u8 each)
                Kind::Rgb if size == 4 => point.1.rgb = [b[0], b[1], b[2]],
                Kind::Rgb if size >= 6 => point.1.rgb = wide_color(b).map(|v| (v >> shift) as u8),
                _ => set_attribute(point, kind, b),
            }
            at += size;
        }
    }

    Ok(())
}

/// Bytes a point's attribute takes in a `BROTLI` node: positions and colors are Morton codes, the rest as they are
const fn brotli_size(kind: Kind, size: usize) -> usize {
    match kind {
        Kind::Position => 16,
        Kind::Rgb => 8,
        _ => size,
    }
}

/// The points of a `BROTLI` node, decompressed: attribute after attribute
fn decode_brotli(bytes: &[u8], layout: &Layout, points: &mut [DecodedPoint]) -> Result<(), String> {
    let point_size: usize = layout
        .attributes
        .iter()
        .map(|&(kind, size)| brotli_size(kind, size))
        .sum();
    let data = inflate(bytes, point_size.checked_mul(points.len()).ok_or_else(too_short)?)?;
    let word = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap_or_default());
    let mut at = 0;

    for &(kind, size) in &layout.attributes {
        let stride = brotli_size(kind, size);
        let block = data.get(at..at + stride * points.len()).ok_or_else(too_short)?;
        // The bits of the three axes past their eighth are those past the 24th of the code
        let shift =
            color_shift(kind != Kind::Rgb || block.as_chunks::<8>().0.iter().all(|b| word(b) & WIDE_COLOR == 0));

        for (point, b) in points.iter_mut().zip(block.chunks_exact(stride)) {
            match kind {
                Kind::Position => {
                    let (upper, lower) = (word(&b[0..8]), word(&b[8..16]));
                    let integers =
                        [0, 1, 2].map(|axis| f64::from(morton_axis(lower, axis) | (morton_axis(upper, axis) << 16)));

                    point.0 = position_of(layout, integers);
                }
                Kind::Rgb => {
                    let code = word(b);

                    point.1.rgb = [0, 1, 2].map(|axis| (morton_axis(code, axis) >> shift) as u8);
                }
                _ => set_attribute(point, kind, b),
            }
        }
        at += stride * points.len();
    }

    Ok(())
}

/// A BROTLI node's bytes decompressed, `held` bytes at most
#[cfg(any(feature = "brotli", test))]
fn inflate(bytes: &[u8], held: usize) -> Result<Vec<u8>, String> {
    let mut decompressed = Capped {
        bytes: Vec::with_capacity(held),
        cap: held,
    };

    brotli_decompressor::BrotliDecompress(&mut std::io::Cursor::new(bytes), &mut decompressed)
        .map_err(|e| format!("a Potree node that does not decompress: {e}"))?;

    Ok(decompressed.bytes)
}

/// Without Brotli (the point cloud module): a BROTLI node is the Potree module's
#[cfg(not(any(feature = "brotli", test)))]
fn inflate(_bytes: &[u8], _held: usize) -> Result<Vec<u8>, String> {
    Err("a BROTLI Potree node needs the Potree module".into())
}

/// A buffer refusing to grow past `cap` bytes: a node decompressed no further than its points (a bomb is an error)
#[cfg(any(feature = "brotli", test))]
struct Capped {
    bytes: Vec<u8>,
    cap: usize,
}

#[cfg(any(feature = "brotli", test))]
impl std::io::Write for Capped {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.bytes.len() + buf.len() > self.cap {
            return Err(std::io::Error::other("a Potree node larger than its points"));
        }
        self.bytes.extend_from_slice(buf);

        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// iTowns' sample lion (Potree 2.0, BROTLI, 3,954,696 points): its metadata, its hierarchy's first chunk, a node
    /// of 9 points
    const METADATA: &[u8] = include_bytes!("../../data/lidar/potree_lion_metadata.json");
    const HIERARCHY: &[u8] = include_bytes!("../../data/lidar/potree_lion_hierarchy.bin");
    const NODE_46: &[u8] = include_bytes!("../../data/lidar/potree_lion_node46.bin");

    #[test]
    fn colors_of_16_bits_are_scaled_alike_over_a_node() {
        let layout = Layout {
            attributes: vec![(Kind::Position, 12), (Kind::Rgb, 6)],
            brotli: false,
            scale: [1.0; 3],
            offset: [0.0; 3],
        };
        let node = |colors: &[[u16; 3]]| -> Vec<u8> {
            colors
                .iter()
                .flat_map(|c| [vec![0; 12], c.iter().flat_map(|v| v.to_le_bytes()).collect()].concat())
                .collect()
        };
        let rgb = |colors: &[[u16; 3]]| -> Vec<[u8; 3]> {
            decode(&node(colors), &layout, colors.len())
                .unwrap()
                .iter()
                .map(|(_, a)| a.rgb)
                .collect()
        };

        // A near-black point of a 16-bit cloud stays near black, a dark channel dark
        assert_eq!(rgb(&[[40_000, 200, 0], [250, 250, 250]]), [[156, 0, 0], [0, 0, 0]]);
        assert_eq!(rgb(&[[200, 100, 0], [250, 250, 250]]), [[200, 100, 0], [250, 250, 250]]);
    }

    #[test]
    fn positions_in_another_size_are_refused() {
        let twice = Layout {
            attributes: vec![(Kind::Position, 12), (Kind::Position, 4)],
            brotli: false,
            scale: [1.0; 3],
            offset: [0.0; 3],
        };

        assert!(Layout::parse(&twice.numbers()).is_err());
    }

    #[test]
    fn reads_the_metadata_and_a_hierarchy_chunk() {
        let potree = parse(METADATA).unwrap();

        assert!(potree.layout.brotli);
        assert!(potree.colors);
        assert_eq!(potree.points, 3_954_696);
        assert_eq!(
            potree.info.root_page,
            Page {
                offset: 0,
                size: 12_650
            }
        );
        assert_eq!(Layout::parse(&potree.layout.numbers()).unwrap(), potree.layout);

        // The altitudes of the points, not of the cube about them (which the lion fills): those of a flat cloud
        let mut json: Value = serde_json::from_slice(METADATA).unwrap();
        let position = &mut json["attributes"][0];

        assert_eq!(position["name"], "position");
        position["min"][2] = 0.5.into();
        position["max"][2] = 0.75.into();
        assert_eq!(parse(json.to_string().as_bytes()).unwrap().altitudes, [0.5, 0.75]);

        let entries = parse_hierarchy(HIERARCHY, Key::ROOT).unwrap();

        assert_eq!(entries.len(), 575);
        assert_eq!(entries[0].key, Key::ROOT);
        assert_eq!(
            (entries[0].count, entries[0].offset, entries[0].size),
            (14_332, 43_988_958, 183_555)
        );
        // The root's mask (95: children 0 to 4 and 6), its children next, breadth first
        assert_eq!(
            entries[1].key,
            Key {
                depth: 1,
                x: 0,
                y: 0,
                z: 0
            }
        );
        assert_eq!(
            entries[6].key,
            Key {
                depth: 1,
                x: 1,
                y: 1,
                z: 0
            }
        );
        assert!(parse_hierarchy(&HIERARCHY[..100], Key::ROOT).is_err());
        assert!(parse(br#"{"version":"1.8"}"#).is_err());
    }

    #[test]
    fn decodes_a_brotli_node() {
        let potree = parse(METADATA).unwrap();
        let points = decode(NODE_46, &potree.layout, 9).unwrap();
        let [min, max] = [
            potree.info.center.map(|c| c - potree.info.halfsize),
            potree.info.center.map(|c| c + potree.info.halfsize),
        ];

        assert_eq!(points.len(), 9);
        // In the cube, colored
        for (p, a) in &points {
            assert!((0..3).all(|i| p[i] >= min[i] - 1e-6 && p[i] <= max[i] + 1e-6), "{p:?}");
            assert_ne!(a.rgb, [255; 3]);
        }
        // More points than it holds, a broken stream: errors
        assert!(decode(NODE_46, &potree.layout, 10).is_err());
        assert!(decode(&NODE_46[..80], &potree.layout, 9).is_err());
    }

    #[test]
    fn decodes_default_records() {
        let layout = Layout {
            attributes: vec![
                (Kind::Position, 12),
                (Kind::Intensity, 2),
                (Kind::Classification, 1),
                (Kind::Rgb, 6),
            ],
            brotli: false,
            scale: [0.01; 3],
            offset: [100.0, 200.0, 0.0],
        };
        let mut record = Vec::new();

        for v in [150i32, -50, 1000] {
            record.extend(v.to_le_bytes());
        }
        record.extend(300u16.to_le_bytes());
        record.push(2);
        for c in [10u16, 20, 30] {
            record.extend(c.to_le_bytes());
        }

        let points = decode(&record, &layout, 1).unwrap();

        assert_eq!(points[0].0, [101.5, 199.5, 10.0]);
        assert_eq!(
            (points[0].1.intensity, points[0].1.class, points[0].1.rgb),
            (300, 2, [10, 20, 30])
        );
        assert!(decode(&record, &layout, 2).is_err());
    }
}
