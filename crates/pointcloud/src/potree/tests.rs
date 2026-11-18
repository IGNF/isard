use super::*;

/// iTowns' sample lion (Potree 2.0, BROTLI, 3,954,696 points): its metadata, its hierarchy's first chunk, a node
/// of 9 points
const METADATA: &[u8] = include_bytes!("../../tests/data/potree_lion_metadata.json");
const HIERARCHY: &[u8] = include_bytes!("../../tests/data/potree_lion_hierarchy.bin");
const NODE_46: &[u8] = include_bytes!("../../tests/data/potree_lion_node46.bin");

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
