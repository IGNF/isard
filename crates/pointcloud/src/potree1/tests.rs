use super::*;
use crate::copc::{Content, Hierarchy};

/// The City of Melbourne (`PotreeConverter` 1.7, UTM 55 S, 254,009,097 points, iTowns' example): its metadata and
/// the root's hierarchy file
const CLOUD: &[u8] = include_bytes!("../../tests/data/potree1_melbourne_cloud.json");
const ROOT: &[u8] = include_bytes!("../../tests/data/potree1_melbourne_r.hrc");

/// The key of a node's name
fn key(name: &str) -> Key {
    name[1..].bytes().fold(Key::ROOT, |k, d| {
        let c = u32::from(d - b'0');

        Key {
            depth: k.depth + 1,
            x: 2 * k.x + ((c >> 2) & 1),
            y: 2 * k.y + ((c >> 1) & 1),
            z: 2 * k.z + (c & 1),
        }
    })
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

    // As the octree reads them: the root's points, a page for each file below
    let mut tree = Hierarchy::new(parse(CLOUD).unwrap().info);

    tree.add_page(0, entries).unwrap();
    assert!(matches!(tree.nodes[0].content, Content::Points { count: 5037, .. }));
    assert!(
        tree.nodes
            .iter()
            .any(|n| n.key == key("r00004") && matches!(n.content, Content::Page(_)))
    );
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

    let points = crate::potree::decode(&record, &node, 1).unwrap();
    let (corner, _) = key("r40").cube(&cloud.info);

    assert_eq!(points[0].0, [corner[0] + 1.5, corner[1] + 0.25, corner[2] + 10.0]);
    assert_eq!(points[0].1.rgb, [10, 20, 30]);
}
