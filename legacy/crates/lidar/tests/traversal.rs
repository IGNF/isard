//! The former point-cloud traversal on the Paris COPC's hierarchy, read from isard-layers' data (until slice 21.2
//! puts the traversal on the streaming)

use glam::DVec3;
use isard_core::loading::Readiness;
use isard_layers::lidar::copc::{Copc, Head, parse_page};
use isard_layers::lidar::files::PointCloudFile;
use isard_lidar::copc::Hierarchy;
use isard_lidar::traversal::*;
use isard_map::camera::Camera;
use isard_map::camera::View;

/// The hierarchy of the Paris tile placed on the plate carrée: x, y of Lambert-93 mapped linearly onto the tile's
/// longitudes and latitudes (enough for the traversal)
fn paris() -> Hierarchy {
    let Head::Ready(copc) = Copc::parse(include_bytes!(
        "../../../../crates/domain/layers/data/lidar/paris_header.bin"
    ))
    .unwrap() else {
        panic!("the whole head is there");
    };
    let mut h = Hierarchy::new(copc.info);
    let added = h
        .add_page(
            0,
            parse_page(include_bytes!(
                "../../../../crates/domain/layers/data/lidar/paris_page.bin"
            ))
            .unwrap(),
        )
        .unwrap();

    for i in std::iter::once(0).chain(added) {
        let [x, y, z] = h.center(i);
        let lon = 2.3434 + (x - 652_000.0) / 1000.0 * 0.0137;
        let lat = 48.8487 + (y - 6_861_000.0) / 1000.0 * 0.009;

        h.place(i, DVec3::new(lon, lat, z + 44.0), 1.0, 1.0);
    }

    h
}

fn view(zoom: f64, pitch: f64) -> View {
    let mut c = Camera::new(2.35, 48.853, zoom);

    c.width = 800.0;
    c.height = 600.0;
    c.pitch = pitch;

    c.view()
}

#[test]
fn far_views_take_the_root_only() {
    let tree = paris();
    let mut s = Selection::default();

    select(
        &[(0, &tree)],
        &view(12.0, 0.0),
        2.0,
        3_000_000,
        &|_| Readiness::Ready,
        &mut s,
    );
    assert_eq!(s.draw, vec![((0, 0), 0)]);
    assert_eq!(s.points, 62_403);
    // Nothing loaded: the root requested
    select(
        &[(0, &tree)],
        &view(12.0, 0.0),
        2.0,
        3_000_000,
        &|_| Readiness::Pending,
        &mut s,
    );
    assert_eq!((s.draw.len(), s.request.as_slice()), (0, &[(0, 0)][..]));
}

#[test]
fn close_views_refine_within_the_budget() {
    let tree = paris();
    let mut s = Selection::default();

    select(
        &[(0, &tree)],
        &view(18.0, 50.0),
        2.0,
        3_000_000,
        &|_| Readiness::Ready,
        &mut s,
    );
    assert!(s.draw.len() > 8, "{}", s.draw.len());
    assert!(s.draw.iter().any(|&((_, i), _)| tree.nodes[i].key.depth >= 3));
    assert!(s.points <= 3_000_000);
    // Coarse first: the root leads
    assert_eq!(s.draw[0].0, (0, 0));

    // A small budget stops the traversal early, the first node always taken
    let mut small = Selection::default();

    select(
        &[(0, &tree)],
        &view(18.0, 50.0),
        2.0,
        200_000,
        &|_| Readiness::Ready,
        &mut small,
    );
    assert!(small.points <= 200_000 && small.draw.len() < s.draw.len());
    select(
        &[(0, &tree)],
        &view(18.0, 50.0),
        2.0,
        10,
        &|_| Readiness::Ready,
        &mut small,
    );
    assert_eq!(small.draw.len(), 1);
}

#[test]
fn nodes_out_of_view_are_left_out() {
    let tree = paris();
    let mut s = Selection::default();
    // Looking at the north-east corner: no node of the south-west at depth 2 or more
    let mut c = Camera::new(2.3565, 48.8573, 19.0);

    c.width = 800.0;
    c.height = 600.0;
    select(&[(0, &tree)], &c.view(), 2.0, 3_000_000, &|_| Readiness::Ready, &mut s);

    let far = s
        .draw
        .iter()
        .filter(|&&((_, i), _)| {
            let k = tree.nodes[i].key;

            k.depth >= 2 && k.x < 1 << (k.depth - 1) && k.y < 1 << (k.depth - 1)
        })
        .count();

    assert_eq!(far, 0);
    assert_ne!(s.draw.len(), 0);
}

#[test]
fn sizes_follow_the_deepest_level_covering_a_node() {
    let tree = paris();
    let mut s = Selection::default();

    select(
        &[(0, &tree)],
        &view(18.0, 50.0),
        2.0,
        3_000_000,
        &|_| Readiness::Ready,
        &mut s,
    );
    for &((_, i), level) in &s.draw {
        assert!(level >= tree.nodes[i].key.depth);
    }

    // A node with a child not drawn keeps its own depth
    let missing = tree.nodes[0].children[0];

    select(
        &[(0, &tree)],
        &view(18.0, 50.0),
        2.0,
        3_000_000,
        &|(_, i)| {
            if i == missing {
                Readiness::Pending
            } else {
                Readiness::Ready
            }
        },
        &mut s,
    );
    assert_eq!(s.draw[0], ((0, 0), 0));
    assert!(s.request.contains(&(0, missing)));
}

#[test]
fn pages_not_loaded_are_asked_for() {
    let Head::Ready(copc) = Copc::parse(include_bytes!(
        "../../../../crates/domain/layers/data/lidar/paris_header.bin"
    ))
    .unwrap() else {
        panic!("the whole head is there");
    };
    let mut tree = Hierarchy::new(copc.info);

    tree.place(0, DVec3::new(2.35, 48.853, 566.0), 1.0, 1.0);

    let mut s = Selection::default();

    select(
        &[(0, &tree)],
        &view(16.0, 0.0),
        2.0,
        3_000_000,
        &|_| Readiness::Pending,
        &mut s,
    );
    assert_eq!((s.pages.as_slice(), s.request.len()), (&[(0, 0)][..], 0));
}

#[test]
fn many_trees_share_the_queue_and_the_budget() {
    let tree = paris();
    let mut s = Selection::default();

    // Two files in view: their roots both, each node keyed by its tree
    select(
        &[(3, &tree), (7, &tree)],
        &view(12.0, 0.0),
        2.0,
        3_000_000,
        &|_| Readiness::Ready,
        &mut s,
    );
    assert_eq!(s.draw, vec![((3, 0), 0), ((7, 0), 0)]);

    // One budget for both: the first root only past it
    select(
        &[(3, &tree), (7, &tree)],
        &view(12.0, 0.0),
        2.0,
        70_000,
        &|_| Readiness::Ready,
        &mut s,
    );
    assert_eq!(s.draw, vec![((3, 0), 0)]);

    // Closer, the nodes of both refined
    select(
        &[(3, &tree), (7, &tree)],
        &view(18.0, 50.0),
        2.0,
        3_000_000,
        &|_| Readiness::Ready,
        &mut s,
    );
    assert!(s.draw.iter().any(|&((k, i), _)| k == 7 && tree.nodes[i].key.depth >= 2));
}

#[test]
fn nodes_leaving_the_selection_stay_drawn_a_while() {
    let mut held = Held::default();
    let ready = |_| Readiness::Ready;
    let mut draw = vec![((0, 0), 0), ((0, 1), 1)];

    assert!(!held.apply(&mut draw, 0.0, 500.0, &ready));

    // Out of the selection for a frame: drawn still, at its level, after the nodes selected
    let mut draw = vec![((0, 0), 0)];

    assert!(held.apply(&mut draw, 100.0, 500.0, &ready));
    assert_eq!(draw, vec![((0, 0), 0), ((0, 1), 1)]);

    // Past the hold, or no longer on the GPU, gone
    let mut draw = vec![((0, 0), 0)];

    assert!(!held.apply(&mut draw, 600.0, 500.0, &ready));
    assert_eq!(draw, vec![((0, 0), 0)]);

    let mut draw = vec![((0, 0), 0), ((0, 1), 1)];

    held.apply(&mut draw, 700.0, 500.0, &ready);

    let mut draw = vec![((0, 0), 0)];

    assert!(!held.apply(&mut draw, 800.0, 500.0, &|id| if id == (0, 1) {
        Readiness::Pending
    } else {
        Readiness::Ready
    }));

    // A file closed: its nodes forgotten
    let mut draw = vec![((0, 0), 0), ((2, 5), 3)];

    held.apply(&mut draw, 900.0, 500.0, &ready);
    held.forget(2);

    let mut draw = vec![((0, 0), 0)];

    assert!(!held.apply(&mut draw, 950.0, 500.0, &ready));
}

/// A file at `bbox`
fn file(url: &str, bbox: [f64; 4]) -> PointCloudFile {
    PointCloudFile {
        url: url.to_owned(),
        bbox,
    }
}

#[test]
fn the_nearest_files_first_those_open_kept() {
    let found = [
        file("far", [2.0, 48.0, 2.01, 48.01]),
        file("near", [2.3, 48.8, 2.31, 48.81]),
        file("nearer", [2.33, 48.84, 2.34, 48.85]),
    ];
    let center = [2.35, 48.85];

    assert_eq!(nearest(&found, center, &[], 2), ["nearer", "near"]);
    // "near" open, twice as far as "nearer" at most: it goes first
    assert_eq!(nearest(&found, [2.325, 48.83], &["near".to_owned()], 1), ["near"]);
}
