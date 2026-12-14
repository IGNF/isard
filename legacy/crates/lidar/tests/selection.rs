//! What the former point cloud traversal selects (`isard_lidar::traversal::select`), recorded before it moves to
//! `graphic-engine::streaming` (slice 21.2): `tests/fixtures/pointcloud-selection.json`. `ISARD_RECORD_SELECTION=1`
//! writes the fixture again; otherwise the traversal must give what it holds.

use isard_core::loading::Readiness;
use isard_layers::lidar::copc::{Copc, Head, Info, Key, parse_page};
use isard_layers::lidar::frame::{Units, unit_metres};
use isard_layers::lidar::{potree, potree1};
use isard_lidar::copc::Hierarchy;
use isard_lidar::stream::place;
use isard_lidar::traversal::{NodeId, Selection, select};
use isard_map::camera::Camera;
use serde_json::{Value, json};

/// The fixture, shared with the target's test
const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../tests/fixtures/pointcloud-selection.json"
);

/// Degrees of longitude and latitude a CRS unit (a metre) moves by: those of Paris (`traversal.rs`' tests)
const DEGREES_PER_UNIT: [f64; 2] = [0.0137e-3, 0.009e-3];

/// A file of a cloud: its hierarchy as far as its first page goes, placed by the linear projection
struct File {
    name: &'static str,
    /// Longitude, latitude its cube's center is placed at
    at: [f64; 2],
    tree: Hierarchy,
}

/// The linear projection of a cube centered on `center` placed at `at`: x, y pairs to longitudes, latitudes
fn linear(center: [f64; 3], at: [f64; 2]) -> impl Fn(&[f64]) -> Result<Vec<f64>, String> {
    move |xy: &[f64]| {
        Ok(xy
            .chunks(2)
            .flat_map(|p| {
                [
                    at[0] + (p[0] - center[0]) * DEGREES_PER_UNIT[0],
                    at[1] + (p[1] - center[1]) * DEGREES_PER_UNIT[1],
                ]
            })
            .collect())
    }
}

/// A hierarchy of `info` with its first page of `entries`, every node placed (no geoid, metres from the projection)
fn placed(name: &'static str, info: Info, entries: Vec<isard_layers::lidar::copc::Entry>, at: [f64; 2]) -> File {
    let mut tree = Hierarchy::new(info);
    let added = tree.add_page(0, entries).expect("the first page");
    let inverse = linear(info.center, at);
    let units = Units {
        geoid: false,
        vertical: 1.0,
        metres: unit_metres(&info, &inverse).expect("metres of a unit"),
        offset: 0.0,
    };
    let nodes: Vec<usize> = std::iter::once(0).chain(added).collect();

    place(&mut tree, &nodes, &units, &inverse).expect("placed");

    File { name, at, tree }
}

fn paris(at: [f64; 2]) -> File {
    let Head::Ready(copc) = Copc::parse(include_bytes!(
        "../../../../crates/domain/layers/data/lidar/paris_header.bin"
    ))
    .expect("a COPC head") else {
        panic!("the whole head is there");
    };

    placed(
        "paris",
        copc.info,
        parse_page(include_bytes!(
            "../../../../crates/domain/layers/data/lidar/paris_page.bin"
        ))
        .expect("a page"),
        at,
    )
}

fn lion() -> File {
    let metadata = potree::parse(include_bytes!(
        "../../../../crates/domain/layers/data/lidar/potree_lion_metadata.json"
    ))
    .expect("a Potree 2.0");
    let entries = potree::parse_hierarchy(
        include_bytes!("../../../../crates/domain/layers/data/lidar/potree_lion_hierarchy.bin"),
        Key::ROOT,
    )
    .expect("a chunk");

    placed("lion", metadata.info, entries, [2.35, 48.853])
}

fn melbourne() -> File {
    let cloud = potree1::parse(include_bytes!(
        "../../../../crates/domain/layers/data/lidar/potree1_melbourne_cloud.json"
    ))
    .expect("a Potree 1.x");
    let entries = potree1::parse_hierarchy(
        include_bytes!("../../../../crates/domain/layers/data/lidar/potree1_melbourne_r.hrc"),
        Key::ROOT,
        cloud.step,
    )
    .expect("a hierarchy file");

    placed("melbourne", cloud.info, entries, [2.35, 48.853])
}

/// A camera: longitude, latitude, zoom, pitch, bearing, width, height
fn camera(view: [f64; 7]) -> Camera {
    let [lon, lat, zoom, pitch, bearing, width, height] = view;
    let mut c = Camera::new(lon, lat, zoom);

    c.pitch = pitch;
    c.bearing = bearing;
    c.width = width;
    c.height = height;

    c
}

fn key_name(key: &Key) -> String {
    format!("{}-{}-{}-{}", key.depth, key.x, key.y, key.z)
}

/// The traversal of `files` seen from `view` for each readiness, error and budget
fn scenarios(files: &[File], view: [f64; 7]) -> Vec<Value> {
    let trees: Vec<(usize, &Hierarchy)> = files.iter().enumerate().map(|(k, f)| (k, &f.tree)).collect();
    let name = |(k, i): NodeId| json!([k, key_name(&files[k].tree.nodes[i].key)]);
    let mut out = Vec::new();

    for ready in ["all", "none", "coarse"] {
        let readiness = |(k, i): NodeId| match ready {
            "all" => Readiness::Ready,
            "none" => Readiness::Pending,
            _ if files[k].tree.nodes[i].key.depth <= 2 => Readiness::Ready,
            _ => Readiness::Pending,
        };

        for max_error in [1.5, 2.0] {
            for budget in [3_000_000u64, 200_000] {
                let mut s = Selection::default();

                select(&trees, &camera(view).view(), max_error, budget, &readiness, &mut s);
                out.push(json!({
                    "ready": ready,
                    "maxError": max_error,
                    "budget": budget,
                    "draw": s.draw.iter().map(|&(id, level)| json!([name(id), level])).collect::<Vec<_>>(),
                    "request": s.request.iter().map(|&id| name(id)).collect::<Vec<_>>(),
                    "pages": s.pages.iter().map(|&id| name(id)).collect::<Vec<_>>(),
                    "points": s.points,
                }));
            }
        }
    }

    out
}

fn case(label: &str, files: &[File], views: &[[f64; 7]]) -> Value {
    json!({
        "case": label,
        "files": files.iter().map(|f| json!({ "file": f.name, "at": f.at })).collect::<Vec<_>>(),
        "views": views
            .iter()
            .map(|&view| json!({ "camera": view, "scenarios": scenarios(files, view) }))
            .collect::<Vec<_>>(),
    })
}

fn recorded() -> Value {
    let notre_dame = [2.35, 48.853];
    let beside = [notre_dame[0] + 1000.0 * DEGREES_PER_UNIT[0], notre_dame[1]];
    let cases = vec![
        case(
            "COPC, one file",
            &[paris(notre_dame)],
            &[
                [2.35, 48.853, 12.0, 0.0, 0.0, 800.0, 600.0],
                [2.35, 48.853, 16.0, 0.0, 0.0, 800.0, 600.0],
                [2.35, 48.853, 18.0, 50.0, 0.0, 800.0, 600.0],
                [2.352, 48.8535, 19.0, 70.0, -60.0, 1280.0, 720.0],
            ],
        ),
        case(
            "COPC, two files traversed as one",
            &[paris(notre_dame), paris(beside)],
            &[
                [2.3568, 48.853, 15.5, 0.0, 0.0, 800.0, 600.0],
                [2.3568, 48.853, 17.5, 60.0, 90.0, 800.0, 600.0],
            ],
        ),
        case(
            "Potree 2.0",
            &[lion()],
            &[
                [2.35, 48.853, 21.0, 0.0, 0.0, 800.0, 600.0],
                [2.35, 48.853, 23.0, 60.0, 30.0, 800.0, 600.0],
            ],
        ),
        case(
            "Potree 1.x",
            &[melbourne()],
            &[
                [2.35, 48.853, 12.0, 0.0, 0.0, 800.0, 600.0],
                [2.36, 48.86, 15.0, 60.0, 0.0, 800.0, 600.0],
            ],
        ),
    ];

    json!({
        "about": "What the former point cloud traversal selects, recorded on isard_lidar::traversal::select (legacy/crates/lidar/tests/selection.rs) before it moves to graphic-engine::streaming (slice 21.2). Files of legacy/crates/lidar/data: paris (the COPC header and root page of a LiDAR HD tile of Notre-Dame), lion (Potree 2.0: metadata and first hierarchy chunk), melbourne (Potree 1.x: cloud.js and root .hrc), each with its first page only. Placement: a linear projection, a CRS unit (metre) moving by degreesPerUnit from the cube's center placed at `at` (longitude, latitude), no geoid, the metres of a unit measured as the layer does (stream::unit_metres), every node placed by stream::place. Cameras: longitude, latitude, zoom, pitch, bearing, width, height. For each view, the nodes ready all, none, or those of depth 2 at most (coarse), the error (CSS pixels) and the point budget: draw: [[file, d-x-y-z], size level] in the traversal's order; request: the nodes to load; pages: the hierarchy pages to load; points: the points of the selection. The former hold of 500 ms (Held) is not recorded (decision D2 of slice 21). Read by the target's test in slice 21.2, which compares as sets and states what the streaming chooses otherwise on purpose.",
        "degreesPerUnit": DEGREES_PER_UNIT,
        "cases": cases,
    })
}

#[test]
fn the_traversal_selects_what_the_fixture_holds() {
    let recorded = recorded();

    if std::env::var_os("ISARD_RECORD_SELECTION").is_some() {
        std::fs::write(FIXTURE, serde_json::to_string_pretty(&recorded).expect("JSON")).expect("fixture written");

        return;
    }

    // Both read by the same parser: serde_json without `float_roundtrip` may read a number a bit off what it wrote
    let recorded: Value = serde_json::from_str(&recorded.to_string()).expect("JSON");
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(FIXTURE).expect("the fixture")).expect("JSON");

    assert_eq!(recorded, fixture);
}
