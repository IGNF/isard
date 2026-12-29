//! What the decoding gives (a COPC chunk, a whole LAS or LAZ file, a Potree node, each through its task: `lidar::task`)
//! and what the files of a cloud cut in
//! tiles are, recorded in `data/lidar/pointcloud-decode.json` and `data/lidar/pointcloud-files.json`.
//! `lidar_selection.rs` records which files and nodes the streaming opens. `ISARD_RECORD_POINTCLOUD=1` writes the
//! fixtures again; otherwise the code must give what they hold.

use isard_graphic_engine::renderer::meshes::vertices::points::STRIDE;
use isard_layers::lidar::copc::{Copc, Head, Info, Key, parse_page};
use isard_layers::lidar::files::PointCloudFile;
use isard_layers::lidar::files::lidar_hd::read_index_tile;
use isard_layers::lidar::files::vpc;
use isard_layers::lidar::frame::node_grid;
use isard_layers::lidar::frame::{PositionGrid, Units, unit_metres};
use isard_layers::lidar::points::Layout;
use isard_layers::lidar::style::intensity_range;
use isard_layers::lidar::task::{self, Loaded, NodePoints, NodeTask, PointCloudTask};
use isard_layers::lidar::{ept, potree};
use serde_json::{Value, json};

const DECODE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/data/lidar/pointcloud-decode.json");
const FILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/data/lidar/pointcloud-files.json");

/// Degrees of longitude and latitude a CRS unit moves by, the cube's center placed at `AT` (as `lidar_selection.rs`)
const DEGREES_PER_UNIT: [f64; 2] = [0.0137e-3, 0.009e-3];
const AT: [f64; 2] = [2.35, 48.853];

/// The node's file, served whole through the `Fetch` port
struct Served(&'static [u8]);

impl isard_system::Fetch for Served {
    type Body = Vec<u8>;

    fn fetch(
        &self,
        _: &isard_system::Request,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, isard_system::FetchError>> {
        std::future::ready(Ok(Some(self.0.to_vec())))
    }
}

/// A node's vertices as its task gives them: `bytes` downloaded, decoded as `points` says, placed by `grid`, read back
/// from the task's words
fn through_task(points: NodePoints, bytes: &'static [u8], grid: PositionGrid) -> Vec<u8> {
    let node = PointCloudTask::Node(NodeTask {
        url: "https://points.test/node".to_owned(),
        range: None,
        points,
        grid: Box::new(grid),
        urgent: true,
    });
    let (served, input) = (Served(bytes), node.to_bytes());
    let run = std::pin::pin!(task::download_and_decode(&served, &input));
    let std::task::Poll::Ready(words) = run.poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) else {
        panic!("served at once");
    };
    let Ok(Loaded::Vertices(vertices)) = Loaded::from_words(words.expect("a node")) else {
        panic!("a node's vertices");
    };

    vertices.bytes().to_vec()
}

/// FNV-1a (64 bits) of `bytes`, in hexadecimal
fn fnv1a(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });

    format!("{hash:016x}")
}

/// The grid positioning the points of node `key` of a hierarchy of `info` (its root page `entries`), by the linear
/// projection, no geoid; the root's when `key` is None
fn node_grid_of(
    info: Info,
    entries: &[isard_layers::lidar::copc::Entry],
    key: Option<Key>,
) -> (PositionGrid, [f64; 3], u32) {
    let center = info.center;
    let inverse = move |xy: &[f64]| -> Result<Vec<f64>, String> {
        Ok(xy
            .chunks(2)
            .flat_map(|p| {
                [
                    AT[0] + (p[0] - center[0]) * DEGREES_PER_UNIT[0],
                    AT[1] + (p[1] - center[1]) * DEGREES_PER_UNIT[1],
                ]
            })
            .collect())
    };
    let units = Units {
        geoid: false,
        vertical: 1.0,
        metres: unit_metres(&info, inverse).expect("metres of a unit"),
        offset: 0.0,
    };
    let key = key.unwrap_or(Key::ROOT);
    // The node's points as its page lists them (none without the page)
    let count = entries
        .iter()
        .find(|entry| entry.key == key && entry.count > 0)
        .map_or(0, |entry| entry.count.unsigned_abs());
    let (grid, anchor, _, _) = node_grid(key.cube(&info), &units, inverse).expect("a grid");

    (grid, anchor.to_array(), count)
}

fn copc_head(bytes: &[u8]) -> Copc {
    match Copc::parse(bytes).expect("a COPC head") {
        Head::Ready(copc) => *copc,
        Head::More(_) => panic!("the whole head is there"),
    }
}

fn layout(copc: &Copc) -> Layout {
    Layout {
        format: copc.header.point_format,
        record_length: usize::from(copc.header.record_length),
        scale: copc.header.scale,
        offset: copc.header.offset,
    }
}

fn node(name: &str, vertices: &[u8], anchor: [f64; 3]) -> Value {
    json!({
        "node": name,
        "points": vertices.len() / STRIDE,
        "fnv1a": fnv1a(vertices),
        "anchor": anchor,
        "intensityRange": intensity_range(vertices),
    })
}

fn decoded() -> Value {
    let mut nodes = Vec::new();
    let paris = copc_head(include_bytes!("../data/lidar/paris_header.bin"));
    let page = parse_page(include_bytes!("../data/lidar/paris_page.bin")).expect("a page");
    let chunks: [(&str, Key, &[u8]); 3] = [
        (
            "paris 4-4-10-1",
            Key {
                depth: 4,
                x: 4,
                y: 10,
                z: 1,
            },
            include_bytes!("../data/lidar/paris_4-4-10-1.laz"),
        ),
        (
            "paris 4-12-5-0",
            Key {
                depth: 4,
                x: 12,
                y: 5,
                z: 0,
            },
            include_bytes!("../data/lidar/paris_4-12-5-0.laz"),
        ),
        (
            "paris 5-23-24-1",
            Key {
                depth: 5,
                x: 23,
                y: 24,
                z: 1,
            },
            include_bytes!("../data/lidar/paris_5-23-24-1.laz"),
        ),
    ];

    for (name, key, chunk) in chunks {
        let (grid, anchor, count) = node_grid_of(paris.info, &page, Some(key));
        let points = NodePoints::Copc {
            laz: paris.laz.clone(),
            layout: layout(&paris),
            count,
        };
        let vertices = through_task(points, chunk, grid);

        nodes.push(node(name, &vertices, anchor));
    }

    // Autzen without its page: its chunk positioned by the root's grid, its count from the COPC sample
    let autzen = copc_head(include_bytes!("../data/lidar/autzen_header.bin"));
    let (grid, anchor, _) = node_grid_of(autzen.info, &[], None);
    let points = NodePoints::Copc {
        laz: autzen.laz.clone(),
        layout: layout(&autzen),
        count: 121,
    };
    let vertices = through_task(points, include_bytes!("../data/lidar/autzen_5-16-2-1.laz"), grid);

    nodes.push(node("autzen 5-16-2-1", &vertices, anchor));

    // The USGS's EPT: a node's whole LAZ file, by the root's grid
    let usgs = ept::parse(include_bytes!("../data/lidar/ept_usgs.json")).expect("an EPT");
    let (grid, anchor, _) = node_grid_of(usgs.info, &[], None);
    let vertices = through_task(
        NodePoints::LasFile,
        include_bytes!("../data/lidar/ept_usgs_2-0-2-2.laz"),
        grid,
    );

    nodes.push(node("ept 2-0-2-2", &vertices, anchor));

    // The lion: its BROTLI node 46 of the first hierarchy chunk, by the root's grid
    let lion = potree::parse(include_bytes!("../data/lidar/potree_lion_metadata.json")).expect("a Potree 2.0");
    let (grid, anchor, _) = node_grid_of(lion.info, &[], None);
    let points = NodePoints::Potree {
        layout: lion.layout.clone(),
        count: 9,
    };
    let vertices = through_task(points, include_bytes!("../data/lidar/potree_lion_node46.bin"), grid);

    nodes.push(node("lion 46", &vertices, anchor));

    json!({
        "about": "What the decoding gives (isard_layers::lidar::points, copc, ept and potree), recorded by crates/domain/layers/tests/lidar_decode.rs: chunks and files of crates/domain/layers/data/lidar decoded into the GPU's vertices (graphic-engine::renderer::meshes::vertices::points, STRIDE bytes each), positioned by lidar::frame::node_grid on the linear projection of lidar_selection.rs (degreesPerUnit from the cube's center placed at `at`, no geoid): the Paris COPC chunks by their node's grid and the count of the root page, Autzen's (121 points), the EPT node's whole LAZ file and the lion's BROTLI node 46 (9 points) by their root's grid. points, fnv1a (64 bits, hexadecimal) of the vertices' bytes, the grid's anchor (ECEF metres), intensityRange (lidar::style::intensity_range).",
        "degreesPerUnit": DEGREES_PER_UNIT,
        "at": AT,
        "nodes": nodes,
    })
}

fn files_json(files: &[PointCloudFile]) -> Vec<Value> {
    files.iter().map(|f| json!({ "url": f.url, "bbox": f.bbox })).collect()
}

fn files() -> Value {
    let tile = (12, 2074, 1409);
    let lidar_hd = read_index_tile(include_bytes!("../data/lidar/lidar_hd_12_2074_1409.pbf"), tile).expect("a tile");
    let vpc_json = br#"{"type":"FeatureCollection","features":[
        {"bbox":[2.3,48.8,0,2.31,48.81,40],"assets":{"data":{"href":"tiles/a.copc.laz"}}},
        {"bbox":[2.31,48.8,2.32,48.81],"assets":{"other":{"href":"https://o.org/b.copc.laz"}}},
        {"assets":{"data":{"href":"c.copc.laz"}}}
    ]}"#;
    let vpc_files = vpc::files(vpc_json, Some("https://h.org/survey/all.vpc")).expect("a VPC");

    json!({
        "about": "The files of a cloud cut in tiles (isard_layers::lidar::files), recorded by crates/domain/layers/tests/lidar_decode.rs: lidarHd, the files (URL, west, south, east, north) of the vector tile of LiDAR HD's tiles over Paris (crates/domain/layers/data/lidar/lidar_hd_12_2074_1409.pbf, tile 12/2074/1409); vpc, those of a Virtual Point Cloud at https://h.org/survey/all.vpc.",
        "lidarHd": { "tile": [tile.0, tile.1, tile.2], "files": files_json(&lidar_hd) },
        "vpc": { "json": String::from_utf8_lossy(vpc_json), "url": "https://h.org/survey/all.vpc", "files": files_json(&vpc_files) },
    })
}

/// `recorded` written to `path` when recording, else checked against it
fn check(path: &str, recorded: &Value) {
    if std::env::var_os("ISARD_RECORD_POINTCLOUD").is_some() {
        std::fs::write(path, serde_json::to_string_pretty(recorded).expect("JSON")).expect("fixture written");

        return;
    }

    // Both read by the same parser: serde_json without `float_roundtrip` may read a number a bit off what it wrote
    let recorded: Value = serde_json::from_str(&recorded.to_string()).expect("JSON");
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON");

    assert!(
        alike(&recorded, &fixture),
        "{path} differs: record it again with ISARD_RECORD_POINTCLOUD=1 if the change is meant\n{recorded}"
    );
}

/// The same JSON, numbers within 1e-9 of each other relatively: a file's bounds go through sines and arctangents,
/// whose last digits differ between platforms' math libraries
fn alike(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap_or(f64::NAN), y.as_f64().unwrap_or(f64::NAN));

            (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0)
        }
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| alike(x, y)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| alike(v, w)))
        }
        _ => a == b,
    }
}

#[test]
fn the_decoding_gives_what_the_fixture_holds() {
    check(DECODE, &decoded());
}

#[test]
fn the_files_are_those_of_the_fixture() {
    check(FILES, &files());
}
