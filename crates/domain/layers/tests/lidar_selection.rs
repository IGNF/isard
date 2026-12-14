//! What the streaming selects of a point cloud's tree (`isard_layers::lidar::source` on `graphic-engine::streaming`,
//! measured by `map::camera::volumes`, the screen's middle first), recorded in `tests/fixtures/pointcloud-selection.json`.
//! It replaces the former traversal's characterization (slice 21.0) on the same files, placements, views, errors and
//! budgets; and records, for the centers of `pointcloud-files.json`'s `nearest` (the former rule, decision D1's
//! reference), the `LiDAR HD` files whose head the streaming asks. `ISARD_RECORD_SELECTION=1` writes the fixture again;
//! otherwise the streaming must give what it holds.

use glam::DVec3;
use isard_graphic_engine::renderer::points::size_level;
use isard_graphic_engine::streaming::Streaming;
use isard_layers::lidar::copc::{Copc, Entry, Head, Info, Key, parse_page};
use isard_layers::lidar::files::PointCloudFile;
use isard_layers::lidar::files::lidar_hd::read_index_tile;
use isard_layers::lidar::frame::{Units, unit_metres};
use isard_layers::lidar::source::{Content, Files, PointCloudSource};
use isard_layers::lidar::{potree, potree1};
use isard_map::camera::volumes::StreamedVolumes;
use isard_map::camera::{Camera, View};
use serde_json::{Value, json};

/// The fixture
const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../tests/fixtures/pointcloud-selection.json"
);

/// Degrees of longitude and latitude a CRS unit (a metre) moves by: those of Paris
const DEGREES_PER_UNIT: [f64; 2] = [0.0137e-3, 0.009e-3];

/// Updates at most: the streaming asks for a level more at each, until it asks for nothing
const UPDATES: u32 = 64;

/// The vector tile of `LiDAR HD`'s index over Paris, and its files
const INDEX_TILE: (u32, u32, u32) = (12, 2074, 1409);

/// A file of a cloud: its URL (its name), its octree, its first hierarchy page, where its cube's center is placed
struct File {
    name: &'static str,
    info: Info,
    entries: Vec<Entry>,
    at: [f64; 2],
}

impl File {
    /// The linear projection of its cube placed at `at`: x, y pairs to longitudes, latitudes
    fn inverse(&self) -> impl Fn(&[f64]) -> Result<Vec<f64>, String> + use<> {
        let (center, at) = (self.info.center, self.at);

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

    /// Its units: no geoid, the metres of a unit measured as the layer does
    fn units(&self) -> Units {
        Units {
            geoid: false,
            vertical: 1.0,
            metres: unit_metres(&self.info, self.inverse()).expect("metres of a unit"),
            offset: 0.0,
        }
    }

    /// Its footprint: west, south, east, north (degrees)
    fn bbox(&self) -> [f64; 4] {
        let [lon, lat] = self.at;
        let half = self.info.halfsize;

        [
            lon - half * DEGREES_PER_UNIT[0],
            lat - half * DEGREES_PER_UNIT[1],
            lon + half * DEGREES_PER_UNIT[0],
            lat + half * DEGREES_PER_UNIT[1],
        ]
    }
}

fn paris(name: &'static str, at: [f64; 2]) -> File {
    let Head::Ready(copc) = Copc::parse(include_bytes!("../data/lidar/paris_header.bin")).expect("a COPC head") else {
        panic!("the whole head is there");
    };

    File {
        name,
        info: copc.info,
        entries: parse_page(include_bytes!("../data/lidar/paris_page.bin")).expect("a page"),
        at,
    }
}

fn lion() -> File {
    let metadata = potree::parse(include_bytes!("../data/lidar/potree_lion_metadata.json")).expect("a Potree 2.0");

    File {
        name: "lion",
        info: metadata.info,
        entries: potree::parse_hierarchy(include_bytes!("../data/lidar/potree_lion_hierarchy.bin"), Key::ROOT)
            .expect("a chunk"),
        at: [2.35, 48.853],
    }
}

fn melbourne() -> File {
    let cloud = potree1::parse(include_bytes!("../data/lidar/potree1_melbourne_cloud.json")).expect("a Potree 1.x");

    File {
        name: "melbourne",
        info: cloud.info,
        entries: potree1::parse_hierarchy(
            include_bytes!("../data/lidar/potree1_melbourne_r.hrc"),
            Key::ROOT,
            cloud.step,
        )
        .expect("a hierarchy file"),
        at: [2.35, 48.853],
    }
}

/// A camera's view: longitude, latitude, zoom, pitch, bearing, width, height
fn view([lon, lat, zoom, pitch, bearing, width, height]: [f64; 7]) -> View {
    let mut camera = Camera::new(lon, lat, zoom);

    camera.pitch = pitch;
    camera.bearing = bearing;
    camera.width = width;
    camera.height = height;

    camera.view()
}

fn key_name(key: &Key) -> String {
    format!("{}-{}-{}-{}", key.depth, key.x, key.y, key.z)
}

/// The streaming of `files` (one: its file; more: a Virtual Point Cloud of them) brought to `view`, each update's
/// requests answered: the VPC, the heads and the first pages from the files, the deeper pages never (not in the data),
/// a node's points at once if `ready` takes its key (else never)
fn stream(
    files: &[File],
    view: &View,
    (max_error, budget): (f64, usize),
    ready: impl Fn(&Key) -> bool,
) -> (PointCloudSource, Streaming<()>) {
    let mut source = PointCloudSource::new(if files.len() == 1 {
        Files::One(files[0].name.to_owned())
    } else {
        Files::Vpc("cloud.vpc".to_owned())
    });
    let mut streaming = Streaming::new(DVec3::ZERO, max_error, usize::MAX);

    streaming.policy.max_weight = budget;
    for update in 0..UPDATES {
        let volumes = StreamedVolumes::new(view, None, |key| source.volume(key)).foveal();

        streaming.update(&source, &volumes, (update == 0, false), f64::from(update) * 1000.0);

        let loads = streaming.take_work().load;

        if loads.is_empty() {
            break;
        }
        for load in loads {
            let children = match source.content(load.key) {
                Some(Content::Vpc(_)) => {
                    let listed = files
                        .iter()
                        .map(|file| PointCloudFile {
                            url: file.name.to_owned(),
                            bbox: file.bbox(),
                        })
                        .collect();

                    source.read_files(load.key, listed)
                }
                Some(Content::Head { file, .. }) => {
                    let file = &files[file];

                    source
                        .read_head(load.key, file.info, file.units(), file.inverse())
                        .expect("a head")
                }
                Some(Content::Page { file, key, .. }) if key == Key::ROOT => {
                    let file = &files[file];

                    source
                        .read_page(load.key, &file.entries, file.inverse())
                        .expect("a page")
                }
                Some(Content::Points { key, .. }) if ready(&key) => {
                    streaming.loaded(load.node, (), 0).expect("waited for");
                    continue;
                }
                _ => continue,
            };

            streaming.children_loaded(load.node, &source, &children);
        }
    }

    (source, streaming)
}

/// What the streaming of `files` selects from `view` for each readiness, error and budget: the nodes drawn and their
/// size level, the nodes and the pages asked for and not there, the points drawn
fn scenarios(files: &[File], camera: [f64; 7]) -> Vec<Value> {
    let view = view(camera);
    let mut out = Vec::new();

    for ready in ["all", "none", "coarse"] {
        for max_error in [1.5, 2.0] {
            for budget in [3_000_000usize, 200_000] {
                let (source, streaming) = stream(files, &view, (max_error, budget), |key: &Key| match ready {
                    "all" => true,
                    "none" => false,
                    _ => key.depth <= 2,
                });
                let tree = streaming.tree();
                let name = |node: u32| match source.content(tree.key(node)) {
                    Some(Content::Points { file, key, .. } | Content::Page { file, key, .. }) => {
                        json!([file, key_name(&key)])
                    }
                    _ => Value::Null,
                };
                let points = |node: u32| match source.content(tree.key(node)) {
                    Some(Content::Points { count, .. }) => u64::from(count),
                    _ => 0,
                };
                let asked = |page: bool| {
                    streaming
                        .wanted()
                        .iter()
                        .copied()
                        .filter(|&node| streaming.awaits(node))
                        .filter(|&node| matches!(source.content(tree.key(node)), Some(Content::Page { .. })) == page)
                        .map(name)
                        .collect::<Vec<_>>()
                };
                let drawn: Vec<u32> = streaming
                    .drawn()
                    .iter()
                    .copied()
                    .filter(|&node| streaming.holds(node))
                    .collect();
                let is_drawn = |node: u32| drawn.contains(&node);

                out.push(json!({
                    "ready": ready,
                    "maxError": max_error,
                    "budget": budget,
                    "draw": drawn.iter().map(|&node| json!([name(node), size_level(tree, node, &is_drawn)])).collect::<Vec<_>>(),
                    "request": asked(false),
                    "pages": asked(true),
                    "points": drawn.iter().map(|&node| points(node)).sum::<u64>(),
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

/// The `LiDAR HD` files whose head the streaming asks seen from `camera` (the index's cells answered from its tile
/// over Paris, empty elsewhere; the heads never, no cap on the requests): the files a view opens (decision D1)
fn lidar_hd_opened(camera: [f64; 7], index: &[PointCloudFile]) -> Vec<String> {
    let view = view(camera);
    let mut source = PointCloudSource::new(Files::LidarHd);
    let mut streaming: Streaming<()> = Streaming::new(DVec3::ZERO, 1.5, usize::MAX);
    let mut opened = Vec::new();

    streaming.max_requests = usize::MAX;
    for update in 0..UPDATES {
        let volumes = StreamedVolumes::new(&view, None, |key| source.volume(key)).foveal();

        streaming.update(&source, &volumes, (update == 0, false), f64::from(update) * 1000.0);

        let loads = streaming.take_work().load;

        if loads.is_empty() {
            break;
        }
        for load in loads {
            match source.content(load.key) {
                Some(Content::Cell { tile, .. }) => {
                    let files = if tile == INDEX_TILE { index.to_vec() } else { Vec::new() };
                    let children = source.read_files(load.key, files);

                    streaming.children_loaded(load.node, &source, &children);
                }
                Some(Content::Head { url, .. }) => {
                    opened.push(url.rsplit('/').next().unwrap_or(url).to_owned());
                }
                _ => {}
            }
        }
    }

    opened
}

fn recorded() -> Value {
    let notre_dame = [2.35, 48.853];
    let beside = [notre_dame[0] + 1000.0 * DEGREES_PER_UNIT[0], notre_dame[1]];
    let cases = vec![
        case(
            "COPC, one file",
            &[paris("paris", notre_dame)],
            &[
                [2.35, 48.853, 12.0, 0.0, 0.0, 800.0, 600.0],
                [2.35, 48.853, 16.0, 0.0, 0.0, 800.0, 600.0],
                [2.35, 48.853, 18.0, 50.0, 0.0, 800.0, 600.0],
                [2.352, 48.8535, 19.0, 70.0, -60.0, 1280.0, 720.0],
            ],
        ),
        case(
            "COPC, two files of a VPC",
            &[paris("paris", notre_dame), paris("beside", beside)],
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
    let index = read_index_tile(include_bytes!("../data/lidar/lidar_hd_12_2074_1409.pbf"), INDEX_TILE).expect("a tile");
    let lidar_hd: Vec<Value> = [[2.35, 48.853], [2.3, 48.87], [2.4, 48.84]]
        .into_iter()
        .flat_map(|[lon, lat]| [14.0, 15.0, 16.0, 17.0].map(|zoom| [lon, lat, zoom, 0.0, 0.0, 800.0, 600.0]))
        .map(|camera| json!({ "camera": camera, "opened": lidar_hd_opened(camera, &index) }))
        .collect();

    json!({
        "about": "What the streaming selects of a point cloud's tree (isard_layers::lidar::source on graphic-engine::streaming, StreamedVolumes::foveal), recorded by crates/domain/layers/tests/lidar_selection.rs (slice 21.2), replacing the former traversal's characterization of slice 21.0 on the same files, placements, views, errors and budgets. Files of crates/domain/layers/data/lidar: paris (the COPC header and root page of a LiDAR HD tile of Notre-Dame), lion (Potree 2.0), melbourne (Potree 1.x), each with its first page only (the deeper pages asked, never answered); two copies of paris a kilometre apart as the files of a Virtual Point Cloud. Placement: a linear projection, a CRS unit (metre) moving by degreesPerUnit from the cube's center placed at `at`, no geoid. Cameras: longitude, latitude, zoom, pitch, bearing, width, height. For each view, the nodes' points answered all, none, or those of depth 2 at most (coarse), the error (CSS pixels) and the point budget (Policy::max_weight): draw: [[file, d-x-y-z], size level (renderer::points::size_level)] in the streaming's order; request: the nodes asked and not there; pages: the hierarchy pages asked and not there; points: the points drawn. On purpose against the former traversal: the streaming's hysteresis (1.15) and no hold of 500 ms (D2), 64 requests in flight at most, an over-budget node skipped and the traversal going on, the files of a VPC opened once their footprint's error counts (D1). lidarHd: the files of LiDAR HD whose head the streaming asks from each camera (the index's cells answered from the tile 12/2074/1409 over Paris, error 1.5, no cap on the requests), to set against pointcloud-files.json's nearest (the former rule: the maxFiles nearest the center).",
        "degreesPerUnit": DEGREES_PER_UNIT,
        "cases": cases,
        "lidarHd": lidar_hd,
    })
}

#[test]
fn the_streaming_selects_what_the_fixture_holds() {
    let recorded = recorded();

    if std::env::var_os("ISARD_RECORD_SELECTION").is_some() {
        std::fs::write(FIXTURE, serde_json::to_string_pretty(&recorded).expect("JSON")).expect("fixture written");

        return;
    }

    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(FIXTURE).expect("the fixture")).expect("JSON");

    assert_eq!(recorded, fixture);
}

