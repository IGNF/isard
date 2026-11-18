use super::*;

const PARIS: &[u8] = include_bytes!("../../tests/data/paris_header.bin");
const PARIS_PAGE: &[u8] = include_bytes!("../../tests/data/paris_page.bin");
const AUTZEN: &[u8] = include_bytes!("../../tests/data/autzen_header.bin");

fn paris() -> Copc {
    match Copc::parse(PARIS).unwrap() {
        Head::Ready(copc) => *copc,
        Head::More(_) => panic!("the whole head is there"),
    }
}

#[test]
fn reads_the_head_of_a_lidar_hd_tile() {
    let copc = paris();

    assert_eq!(copc.info.center, [652_500.0, 6_861_500.0, 522.21]);
    assert_eq!(copc.info.halfsize, 500.0);
    assert!((copc.info.spacing - 6.802_721).abs() < 1e-6);
    assert_eq!(
        copc.info.root_page,
        Page {
            offset: 102_014_894,
            size: 12_832
        }
    );
    assert_eq!(copc.laz.len(), 40);
    assert!(copc.wkt.as_deref().unwrap().contains("Lambert-93"));
    // Cut before the end of the VLRs: the bytes needed
    assert_eq!(Copc::parse(&PARIS[..600]).unwrap(), Head::More(1418));
}

#[test]
fn reads_the_head_of_autzen_with_its_colors() {
    let Head::Ready(copc) = Copc::parse(AUTZEN).unwrap() else {
        panic!("the whole head is there");
    };

    assert_eq!((copc.header.point_format, copc.header.record_length), (7, 36));
    assert!(copc.wkt.as_deref().unwrap().contains("Oregon GIC Lambert (ft)"));
}

#[test]
fn reads_the_root_page() {
    let entries = parse_page(PARIS_PAGE).unwrap();

    assert_eq!(entries.len(), 401);

    let root = entries.iter().find(|e| e.key == Key::ROOT).unwrap();

    assert_eq!((root.offset, root.size, root.count), (101_315_967, 697_096, 62_403));
    assert!(entries.iter().all(|e| e.count > 0 && e.key.depth <= 5));

    let mut h = Hierarchy::new(paris().info);
    let added = h.add_page(0, entries).unwrap();

    assert_eq!(added.len(), 400);
    assert_eq!(h.nodes.len(), 401);
    assert_eq!(
        h.nodes[0].content,
        Content::Points {
            offset: 101_315_967,
            size: 697_096,
            count: 62_403
        }
    );
    // Every node under its parent, each child one level deeper
    for (i, n) in h.nodes.iter().enumerate() {
        for &c in &n.children {
            assert_eq!(h.nodes[c].key.parent(), Some(n.key), "{i}");
        }
    }

    let total: u64 = h
        .nodes
        .iter()
        .map(|n| match n.content {
            Content::Points { count, .. } => u64::from(count),
            _ => 0,
        })
        .sum();

    assert_eq!(total, paris().header.point_count);
}

#[test]
fn cubes_halve_at_each_level() {
    let info = paris().info;
    let close = |(a, s): ([f64; 3], f64), (b, t): ([f64; 3], f64)| {
        (s - t).abs() < 1e-9 && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9)
    };

    assert!(close(Key::ROOT.cube(&info), ([652_000.0, 6_861_000.0, 22.21], 1000.0)));

    let k = Key {
        depth: 2,
        x: 3,
        y: 1,
        z: 0,
    };

    assert!(close(k.cube(&info), ([652_750.0, 6_861_250.0, 22.21], 250.0)));
    assert!(k.within(&Key::ROOT) && k.within(&k) && !Key::ROOT.within(&k));
    assert_eq!(k.parent().unwrap().parent(), Some(Key::ROOT));
}

fn entry(depth: u32, x: u32, y: u32, z: u32, count: i32) -> Entry {
    Entry {
        key: Key { depth, x, y, z },
        offset: 1000,
        size: 10,
        count,
    }
}

#[test]
fn pages_below_pages_load_later() {
    let mut h = Hierarchy::new(paris().info);
    // The root page: the root, one child with its points, one child whose page is elsewhere, a grandchild whose
    // parent is missing (added empty), an entry outside the root's subtree is impossible here
    let added = h
        .add_page(
            0,
            vec![
                entry(1, 1, 0, 0, -1),
                entry(0, 0, 0, 0, 5),
                entry(1, 0, 0, 0, 7),
                entry(2, 3, 3, 3, 9),
            ],
        )
        .unwrap();

    assert_eq!(added.len(), 4);

    let child = h.index[&Key {
        depth: 1,
        x: 1,
        y: 0,
        z: 0,
    }];

    assert_eq!(h.page(child), Some(Page { offset: 1000, size: 10 }));

    let missing = h.index[&Key {
        depth: 1,
        x: 1,
        y: 1,
        z: 1,
    }];

    assert_eq!(h.nodes[missing].content, Content::Empty);
    assert_eq!(h.nodes[missing].children.len(), 1);

    // Its page: the node itself, a child; an entry of another subtree is left out
    let added = h
        .add_page(
            child,
            vec![entry(1, 1, 0, 0, 3), entry(2, 2, 0, 1, 4), entry(2, 0, 0, 0, 4)],
        )
        .unwrap();

    assert_eq!(added.len(), 1);
    assert!(matches!(h.nodes[child].content, Content::Points { count: 3, .. }));
    assert_eq!(h.nodes[child].children.len(), 1);
}

#[test]
fn malformed_pages_are_errors() {
    assert!(parse_page(&PARIS_PAGE[..33]).is_err());

    let mut bad = PARIS_PAGE[..64].to_vec();

    // x past its level
    bad[4..8].copy_from_slice(&5i32.to_le_bytes());
    bad[0..4].copy_from_slice(&1i32.to_le_bytes());
    assert!(parse_page(&bad).is_err());

    let mut bad = PARIS_PAGE[..64].to_vec();

    bad[0..4].copy_from_slice(&(-1i32).to_le_bytes());
    assert!(parse_page(&bad).is_err());

    let mut bad = PARIS_PAGE[..64].to_vec();

    bad[28..32].copy_from_slice(&(-7i32).to_le_bytes());
    assert!(parse_page(&bad).is_err());
}

#[test]
fn hierarchies_stay_within_their_bounds() {
    let mut h = Hierarchy::new(paris().info);

    h.max_nodes = 10;

    let many: Vec<Entry> = (0..64).map(|i| entry(3, i % 8, i / 8, 0, 1)).collect();

    assert!(h.add_page(0, many).is_err());
    assert_eq!(h.nodes.len(), 1);
    assert_eq!(h.nodes[0].content, Content::Empty);
    // A page of a node already loaded adds nothing
    assert!(h.add_page(0, vec![entry(1, 0, 0, 0, 2)]).is_ok());
    assert!(h.add_page(99, vec![]).is_err());

    // Two deep entries, few as entries but with the nodes missing above them past the bound
    let mut h = Hierarchy::new(paris().info);

    h.max_nodes = 10;
    assert!(
        h.add_page(0, vec![entry(6, 0, 0, 0, 1), entry(6, 63, 63, 63, 1)])
            .is_err()
    );
    assert_eq!(h.nodes.len(), 1);
}

#[test]
fn nodes_are_placed_in_metres() {
    let mut h = Hierarchy::new(paris().info);

    h.add_page(0, parse_page(PARIS_PAGE).unwrap()).unwrap();
    assert_eq!(h.center(0), [652_500.0, 6_861_500.0, 522.21]);
    h.place(0, DVec3::new(2.35, 48.85, 80.0), 1.0, 1.0);
    assert!((h.nodes[0].radius - 500.0 * 3f64.sqrt()).abs() < 1e-9);
    assert!((h.nodes[0].spacing - 6.802_721).abs() < 1e-6);

    // In feet, a node's sphere and spacing in metres
    let deep = h.nodes.iter().position(|n| n.key.depth == 3).unwrap();

    h.place(deep, DVec3::ZERO, 0.3048, 0.3048);
    assert!((h.nodes[deep].spacing - 6.802_721 * 0.3048 / 8.0).abs() < 1e-6);
}
