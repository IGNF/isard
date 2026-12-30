//! Domain · lidar — Potree 1.x read: its metadata, its hierarchy files, its nodes' names; does not know how the octree
//! is traversed or drawn. Potree 1.x (`PotreeConverter` 1.x): an octree of files beside its `cloud.js`, as EPT's. Its
//! metadata (the cube, the spacing, the attributes, the scale) gives the same `Info` as a COPC file's; its hierarchy
//! files (`r….hrc`, every `hierarchyStepSize` levels: 5 bytes a node, breadth first from the file's node) the same
//! entries as COPC's pages; each node's points the whole file `r….bin` (interleaved records, decoded as a Potree 2.0's
//! `DEFAULT` node, its positions from the node's corner) or `r….laz` (`laz::decompress_file`), decoded in the workers.
//! A node is named by the path of its children from the root, `r` then a digit a level (x the bit 4, y 2, z 1), its
//! files in folders of `hierarchyStepSize` digits.

use crate::lidar::copc::{Entry, Info, Key, Page};
use crate::lidar::json::cube_side;
use crate::lidar::potree::{Kind, Layout};
use serde_json::Value;

/// How the nodes' points are stored
#[derive(Clone, Debug, PartialEq)]
pub enum Nodes {
    /// `r….bin`: interleaved records, as `layout` says (its offset each node's corner)
    Binary(Layout),
    /// `r….laz` or `r….las`: a LAS file each (the extension)
    Las(&'static str),
}

/// What the reader keeps of a `cloud.js`
#[derive(Clone, Debug, PartialEq)]
pub struct Potree1 {
    /// The octree's cube and spacing, as COPC's (its root page: the root's hierarchy file)
    pub info: Info,
    /// How its nodes' points are stored
    pub nodes: Nodes,
    /// The folder of its nodes, relative to the `cloud.js` (`octreeDir`)
    pub octree_dir: String,
    /// Levels a hierarchy file holds
    pub step: u32,
    /// Its CRS: the projection it gives (proj4), None without
    pub crs: Option<String>,
    /// Points of the whole cloud
    pub points: u64,
    /// The lowest and highest altitudes of its points (`tightBoundingBox`, else the cube's)
    pub altitudes: [f64; 2],
    /// Its points have colors
    pub colors: bool,
}

/// The kind and bytes a point of a `PotreeConverter` 1.x attribute, None for one it does not write
fn attribute(name: &str) -> Option<(Kind, usize)> {
    Some(match name {
        "POSITION_CARTESIAN" => (Kind::Position, 12),
        "COLOR_PACKED" | "RGBA_PACKED" => (Kind::Rgb, 4),
        "INTENSITY" => (Kind::Intensity, 2),
        "CLASSIFICATION" => (Kind::Classification, 1),
        "RETURN_NUMBER" => (Kind::ReturnNumber, 1),
        "NUMBER_OF_RETURNS" => (Kind::NumberOfReturns, 1),
        "FILLER_1B" => (Kind::Other, 1),
        "SOURCE_ID" | "NORMAL_SPHEREMAPPED" | "NORMAL_OCT16" => (Kind::Other, 2),
        "SPACING" | "INDICES" => (Kind::Other, 4),
        "GPS_TIME" => (Kind::Other, 8),
        "NORMAL" | "NORMAL_FLOATS" | "COLOR_FLOATS_1" | "COLOR_FLOATS_255" => (Kind::Other, 12),
        _ => return None,
    })
}

/// A box of `cloud.js` (`lx`, `ly`, `lz`, `ux`, `uy`, `uz`): its lowest and highest corners
fn bounds(value: &Value) -> Option<([f64; 3], [f64; 3])> {
    let get = |name: &str| value[name].as_f64().filter(|v| v.is_finite());

    Some((
        [get("lx")?, get("ly")?, get("lz")?],
        [get("ux")?, get("uy")?, get("uz")?],
    ))
}

/// The metadata of a Potree 1.x cloud (`cloud.js`)
///
/// # Errors
///
/// Errors on what is not JSON or not Potree 1.4 to 1.8 (the versions before store floats), a bounding box that is not
/// a cube, attributes it does not know or without positions
pub fn parse(bytes: &[u8]) -> Result<Potree1, String> {
    let json: Value = serde_json::from_slice(bytes).map_err(|e| format!("cloud.js: {e}"))?;
    let minor = json["version"]
        .as_str()
        .and_then(|v| v.strip_prefix("1."))
        .and_then(|m| m.parse::<u32>().ok());

    if minor.is_none_or(|m| m < 4) {
        return Err("cloud.js: Potree 1.4 to 1.8 is read".into());
    }

    let (min, max) = bounds(&json["boundingBox"]).ok_or("cloud.js without its bounding box")?;
    let side = cube_side(min, max).ok_or("cloud.js's bounding box is not a cube")?;

    let scale = json["scale"]
        .as_f64()
        .filter(|s| s.is_finite() && *s > 0.0)
        .ok_or("cloud.js without its scale")?;
    let nodes = match &json["pointAttributes"] {
        Value::String(s) if s == "LAZ" => Nodes::Las("laz"),
        Value::String(s) if s == "LAS" => Nodes::Las("las"),
        Value::Array(names) => {
            // A loop, not a collect into a Result: the engine holds this parser, its size counts
            let mut attributes = Vec::with_capacity(names.len());

            for given in names {
                // A name, or since 1.8 an object of a name and a size
                let name = given.as_str().or_else(|| given["name"].as_str()).unwrap_or("");
                let sized = || {
                    Some((
                        Kind::Other,
                        given["size"].as_u64().and_then(|size| size.try_into().ok())?,
                    ))
                };

                attributes.push(
                    attribute(name)
                        .or_else(sized)
                        .ok_or_else(|| format!("a Potree attribute {name}: not read"))?,
                );
            }

            if !attributes.contains(&(Kind::Position, 12)) {
                return Err("cloud.js without positions".into());
            }

            Nodes::Binary(Layout {
                attributes,
                brotli: false,
                scale: [scale; 3],
                offset: [0.0; 3],
            })
        }
        _ => return Err("Potree nodes in another format than binary, LAS and LAZ: not read".into()),
    };
    let spacing = json["spacing"]
        .as_f64()
        .filter(|s| *s > 0.0)
        .ok_or("cloud.js without its spacing")?;
    let step = json["hierarchyStepSize"]
        .as_u64()
        .and_then(|s| u32::try_from(s).ok())
        .filter(|s| (1..=16).contains(s))
        .ok_or("cloud.js without its hierarchy step")?;
    let tight = bounds(&json["tightBoundingBox"]);

    Ok(Potree1 {
        info: Info {
            center: [0, 1, 2].map(|i| f64::midpoint(min[i], max[i])),
            halfsize: side / 2.0,
            spacing,
            root_page: Page { offset: 0, size: 0 },
        },
        colors: match &nodes {
            Nodes::Binary(layout) => layout.attributes.iter().any(|&(kind, _)| kind == Kind::Rgb),
            // Each file says: those of the LAS formats with them
            Nodes::Las(_) => true,
        },
        nodes,
        octree_dir: json["octreeDir"]
            .as_str()
            .map_or("data", |dir| dir.strip_suffix('/').unwrap_or(dir))
            .to_owned(),
        step,
        crs: json["projection"]
            .as_str()
            .filter(|p| !p.trim().is_empty())
            .map(str::to_owned),
        points: json["points"].as_u64().unwrap_or(0),
        altitudes: tight.map_or([min[2], max[2]], |(low, high)| [low[2], high[2]]),
    })
}

/// A node's name: `r`, then its child's digit at each level (x the bit 4, y 2, z 1)
#[must_use]
pub fn name(key: &Key) -> String {
    let digits = (1..=key.depth).map(|level| {
        let shift = key.depth - level;
        let bit = |v: u32| (v >> shift) & 1;

        char::from(b'0' + (bit(key.x) << 2 | bit(key.y) << 1 | bit(key.z)) as u8)
    });

    std::iter::once('r').chain(digits).collect()
}

/// Where a node's file is, from the octree's folder: `r`, then a folder for each whole `step` digits of its name,
/// then the file (`r/01234/r0123456.bin` at a step of 5)
#[must_use]
pub fn path(key: &Key, step: u32, extension: &str) -> String {
    let name = name(key);
    let digits = &name[1..];
    let step = step.max(1) as usize;
    let mut out = String::from("r");

    for part in digits.as_bytes().chunks_exact(step) {
        out.push('/');
        out.push_str(std::str::from_utf8(part).unwrap_or_default());
    }

    format!("{out}/{name}.{extension}")
}

/// Bytes of a node in a hierarchy file
const NODE: usize = 5;

/// The entries of the hierarchy file of `root`: each node's point count, from its child mask and count (5 bytes,
/// breadth first from `root`); a node at a level of the step (but `root`) with children has a file of its own
/// (count -1), as have the children the file names but does not hold. Not ranges: an offset unused and a size of 1, a
/// node's file found by its key
///
/// # Errors
///
/// Errors on a file that is not a whole number of nodes, or deeper than `copc::MAX_DEPTH`
pub fn parse_hierarchy(bytes: &[u8], root: Key, step: u32) -> Result<Vec<Entry>, String> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(NODE) {
        return Err("a Potree hierarchy file of a wrong size".into());
    }

    let step = step.max(1);
    let entry = |key: Key, count: i32| Entry {
        key,
        offset: 0,
        size: 1,
        count,
    };
    let mut nodes = bytes.as_chunks::<NODE>().0.iter();
    // Breadth first: the nodes named, read in order
    let mut queue = vec![root];
    let mut entries = Vec::with_capacity(bytes.len() / NODE);
    let mut next = 0;

    while let Some(&key) = queue.get(next) {
        next += 1;
        let Some(node) = nodes.next() else {
            // Named by its parent, its hierarchy in a file of its own
            if key.depth.is_multiple_of(step) {
                entries.push(entry(key, -1));
            }
            continue;
        };
        let mask = node[0];
        let count = i32::try_from(u32::from_le_bytes([node[1], node[2], node[3], node[4]]))
            .map_err(|_| "a Potree node of too many points")?;
        let own = key != root && key.depth.is_multiple_of(step) && mask != 0;

        entries.push(entry(key, if own { -1 } else { count }));
        if own {
            continue;
        }
        for child in 0..8u32 {
            if mask & (1 << child) != 0 {
                queue.push(key.child(child).ok_or("a Potree hierarchy too deep")?);
            }
        }
    }

    Ok(entries)
}

/// The layout of a node's records: the cloud's, its offset the node's corner
#[must_use]
pub fn node_layout(layout: &Layout, info: &Info, key: &Key) -> Layout {
    Layout {
        offset: key.cube(info).0,
        ..layout.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The City of Melbourne (`PotreeConverter` 1.7, UTM 55 S, 254,009,097 points, iTowns' example): its metadata and
    /// the root's hierarchy file
    const CLOUD: &[u8] = include_bytes!("../../data/lidar/potree1_melbourne_cloud.json");
    const ROOT: &[u8] = include_bytes!("../../data/lidar/potree1_melbourne_r.hrc");

    /// The key of a node's name
    fn key(name: &str) -> Key {
        name[1..]
            .bytes()
            .fold(Key::ROOT, |k, d| k.child(u32::from(d - b'0')).unwrap())
    }

    #[test]
    fn reads_the_metadata() {
        let cloud = parse(CLOUD).unwrap();

        assert_eq!(cloud.points, 254_009_097);
        assert_eq!(
            (cloud.step, cloud.octree_dir.as_str(), cloud.crs.as_deref()),
            (5, "data", None)
        );
        assert!(cloud.colors);
        assert_eq!(
            cloud.info.halfsize,
            (323_500.010_057_443_6 - 314_499.990_237_179_06) / 2.0
        );
        assert!((cloud.altitudes[0] + 20.004).abs() < 1e-3 && (cloud.altitudes[1] - 302.025).abs() < 1e-3);
        assert_eq!(
            cloud.nodes,
            Nodes::Binary(Layout {
                attributes: vec![(Kind::Position, 12), (Kind::Rgb, 4)],
                brotli: false,
                scale: [0.001; 3],
                offset: [0.0; 3],
            })
        );

        // Before 1.4 (floats), unknown attributes, not a cube: errors
        let old = String::from_utf8_lossy(CLOUD).replace("\"1.7\"", "\"1.3\"");
        let other = String::from_utf8_lossy(CLOUD).replace("COLOR_PACKED", "CURVATURE");

        assert!(parse(old.as_bytes()).is_err());
        assert!(parse(other.as_bytes()).unwrap_err().contains("CURVATURE"));
        assert!(parse(br#"{"version":"2.0"}"#).is_err());

        // 1.8: each attribute an object, one not known passed over by its size
        let mut objects: Value = serde_json::from_slice(CLOUD).unwrap();

        objects["version"] = Value::from("1.8");
        objects["pointAttributes"] = serde_json::json!([
            { "name": "POSITION_CARTESIAN", "size": 12, "elements": 3, "elementSize": 4, "type": "int32" },
            { "name": "curvature", "size": 8, "elements": 1, "elementSize": 8, "type": "double" },
        ]);
        let Nodes::Binary(layout) = parse(&serde_json::to_vec(&objects).unwrap()).unwrap().nodes else {
            panic!("interleaved nodes")
        };

        assert_eq!(layout.attributes, [(Kind::Position, 12), (Kind::Other, 8)]);
        let mut laz: Value = serde_json::from_slice(CLOUD).unwrap();

        laz["pointAttributes"] = Value::from("LAZ");
        assert!(matches!(
            parse(&serde_json::to_vec(&laz).unwrap()),
            Ok(Potree1 {
                nodes: Nodes::Las("laz"),
                ..
            })
        ));
    }

    #[test]
    fn names_the_files_of_a_node() {
        assert_eq!(name(&Key::ROOT), "r");
        assert_eq!(name(&key("r40")), "r40");
        assert_eq!(key("r40").x, 2);
        assert_eq!(path(&Key::ROOT, 5, "hrc"), "r/r.hrc");
        assert_eq!(path(&key("r0123"), 5, "bin"), "r/r0123.bin");
        assert_eq!(path(&key("r00004"), 5, "hrc"), "r/00004/r00004.hrc");
        assert_eq!(path(&key("r0000412345"), 5, "bin"), "r/00004/12345/r0000412345.bin");
    }

    #[test]
    fn reads_a_hierarchy_file() {
        let entries = parse_hierarchy(ROOT, Key::ROOT, 5).unwrap();
        let find = |n: &str| entries.iter().find(|e| e.key == key(n)).map(|e| e.count);

        // 794 nodes, from the root to level 5: those of level 5 with children in files of their own
        assert_eq!(entries.len(), 794);
        assert_eq!(find("r"), Some(5037));
        assert_eq!(find("r40"), Some(265));
        assert_eq!(find("r00004"), Some(-1));

        // Its own file (level 5): itself first, with its points
        let own = parse_hierarchy(&[0x50, 0x9b, 0x08, 0, 0, 0, 1, 0, 0, 0], key("r00004"), 5).unwrap();

        assert_eq!(own[0].count, 2203);
        assert_eq!(own[1].key, key("r000044"));

        assert!(parse_hierarchy(&ROOT[..7], Key::ROOT, 5).is_err());
    }

    #[test]
    fn decodes_a_node_from_its_corner() {
        let cloud = parse(CLOUD).unwrap();
        let Nodes::Binary(layout) = &cloud.nodes else {
            unreachable!()
        };
        let node = node_layout(layout, &cloud.info, &key("r40"));
        let mut record = Vec::new();

        for v in [1500u32, 250, 10_000] {
            record.extend(v.to_le_bytes());
        }
        record.extend([10, 20, 30, 255]);

        let points = crate::lidar::potree::decode(&record, &node, 1).unwrap();
        let (corner, _) = key("r40").cube(&cloud.info);

        assert_eq!(points[0].0, [corner[0] + 1.5, corner[1] + 0.25, corner[2] + 10.0]);
        assert_eq!(points[0].1.rgb, [10, 20, 30]);
    }
}
