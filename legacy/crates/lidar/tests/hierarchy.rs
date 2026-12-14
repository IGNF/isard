//! The former point-cloud hierarchy on the Paris COPC's pages, read from isard-layers' data (until slice 21.2 puts
//! the nodes on the spatial tree)

use glam::DVec3;
use isard_layers::lidar::copc::Key;
use isard_layers::lidar::copc::{Copc, Head, parse_page};
use isard_layers::lidar::{ept, potree1};
use isard_lidar::copc::*;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../crates/domain/layers/data/lidar/");

fn data(name: &str) -> Vec<u8> {
    std::fs::read(format!("{DATA}{name}")).expect("a point cloud file of isard-layers' data")
}

fn paris() -> Copc {
    match Copc::parse(&data("paris_header.bin")).unwrap() {
        Head::Ready(copc) => *copc,
        Head::More(_) => panic!("the whole head is there"),
    }
}

#[test]
fn reads_the_root_page() {
    let entries = parse_page(&data("paris_page.bin")).unwrap();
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
fn nodes_are_placed_in_metres() {
    let mut h = Hierarchy::new(paris().info);

    h.add_page(0, parse_page(&data("paris_page.bin")).unwrap()).unwrap();
    assert_eq!(h.center(0), [652_500.0, 6_861_500.0, 522.21]);
    h.place(0, DVec3::new(2.35, 48.85, 80.0), 1.0, 1.0);
    assert!((h.nodes[0].radius - 500.0 * 3f64.sqrt()).abs() < 1e-9);
    assert!((h.nodes[0].spacing - 6.802_721).abs() < 1e-6);

    // In feet, a node's sphere and spacing in metres
    let deep = h.nodes.iter().position(|n| n.key.depth == 3).unwrap();

    h.place(deep, DVec3::ZERO, 0.3048, 0.3048);
    assert!((h.nodes[deep].spacing - 6.802_721 * 0.3048 / 8.0).abs() < 1e-6);
}

#[test]
fn an_ept_hierarchy_is_read_as_a_page() {
    let usgs = ept::parse(&data("ept_usgs.json")).unwrap();
    let entries = ept::parse_hierarchy(br#"{"0-0-0-0": 36873, "1-0-1-1": 8473, "4-3-2-9": -1}"#).unwrap();
    let mut tree = Hierarchy::new(usgs.info);
    let added = tree.add_page(0, entries).unwrap();

    assert!(
        added
            .iter()
            .any(|&i| matches!(tree.nodes[i].content, Content::Points { count: 8473, .. }))
    );
    assert!(matches!(tree.nodes[0].content, Content::Points { count: 36_873, .. }));
}

#[test]
fn a_potree_1_hierarchy_file_is_read_as_a_page() {
    let cloud = potree1::parse(&data("potree1_melbourne_cloud.json")).unwrap();
    let entries = potree1::parse_hierarchy(&data("potree1_melbourne_r.hrc"), Key::ROOT, 5).unwrap();
    // Node r00004: four children 0 (x, y, z bits clear), then child 4 (x bit set)
    let r00004 = Key {
        depth: 5,
        x: 1,
        y: 0,
        z: 0,
    };
    let mut tree = Hierarchy::new(cloud.info);

    tree.add_page(0, entries).unwrap();
    assert!(matches!(tree.nodes[0].content, Content::Points { count: 5037, .. }));
    assert!(
        tree.nodes
            .iter()
            .any(|n| n.key == r00004 && matches!(n.content, Content::Page(_)))
    );
}
