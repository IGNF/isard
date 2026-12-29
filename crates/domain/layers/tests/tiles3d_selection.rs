//! What the streaming of a tileset selects (`graphic-engine::streaming` over `city::tiles3d::source`, measured by
//! `map::camera::volumes`), against what a plain traversal of the tree selects, without
//! hysteresis nor holding (`tests/fixtures/tiles3d-selection.json`): for real tilesets
//! (`data/tiles3d/tilesets`), seen from recorded cameras with the tiles' contents all ready, none ready, or the coarse
//! ones only, a focus box and a flight: the tiles drawn, those standing in, the tiles asked, the siblings out of view
//! asked ahead, compared as sets. Where the streaming chooses otherwise on purpose, the fixture says so: the scenario's
//! `streamed` holds what it selects, and the fixture's `stated` why (`ISARD_RECORD_STREAMED=1` writes them, then
//! `bunx biome format --write` gives the file its form back).
//!
//! The streaming runs as the 3D Tiles layer runs it (`crates/domain/layers/src/city/tiles3d/layer.rs`), at a still view until
//! nothing more is asked: each tileset asked is read into its tile's children (a file the case does not hold left
//! asked), each tile's content given back as the scenario has it ready, the others left asked. Its requests are not
//! capped here (the layer asks a few at a time, in the same order).

use isard_graphic_engine::spatial::{HAS_CONTENT, NO_NODE};
use isard_graphic_engine::streaming::{Motion, Policy, SIBLINGS, Streaming};
use isard_layers::city::tiles3d::source::{COVERAGE_LEVELS, ROOT, Tiles3dSource};
use isard_layers::city::tiles3d::tileset::Content;
use isard_map::camera::volumes::Focus;
use isard_map::camera::{Camera, View};
use isard_system::url::resolve_signed;
use serde_json::{Value as Json, json};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

fn fixture_path() -> String {
    format!(
        "{}/../../../tests/fixtures/tiles3d-selection.json",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// The files of a folder of `data/tiles3d/tilesets` by their URL: the folder mirrors the server
fn files(name: &str, url: &str, out: &mut HashMap<String, Vec<u8>>) {
    fn walk(folder: &Path, relative: &str, out: &mut Vec<(String, std::path::PathBuf)>) {
        for entry in std::fs::read_dir(folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            let name = path.file_name().expect("a name").to_string_lossy().into_owned();
            let relative = format!("{relative}{name}");

            if path.is_dir() {
                walk(&path, &format!("{relative}/"), out);
            } else {
                out.push((relative, path));
            }
        }
    }

    let mut found = Vec::new();

    walk(
        Path::new(&format!("{}/data/tiles3d/tilesets/{name}", env!("CARGO_MANIFEST_DIR"))),
        "",
        &mut found,
    );
    for (relative, path) in found {
        out.insert(resolve_signed(url, &relative), std::fs::read(path).expect("a file"));
    }
}

/// A camera as the fixture writes it: longitude, latitude, zoom, pitch, bearing, then the screen's width and height
fn camera(c: &Json) -> View {
    let n = |i: usize| c[i].as_f64().expect("a number");
    let mut camera = Camera::new(n(0), n(1), n(2));

    camera.width = n(5);
    camera.height = n(6);
    camera.set_view(n(0), n(1), n(2), n(3), n(4));
    camera.view()
}

/// The streaming as the 3D Tiles layer sets it up, at the fixture's error, its requests not capped
fn streaming(max_error: f64) -> Streaming<()> {
    let mut streaming = Streaming::new(glam::DVec3::ZERO, max_error, usize::MAX);

    streaming.max_requests = usize::MAX;
    streaming.hysteresis = 1.0;
    streaming.policy = Policy {
        ask_refined: true,
        siblings: SIBLINGS,
        keep: true,
        skip_flown_levels: true,
        ..Policy::default()
    };

    streaming
}

/// Whether the content of tile `key` is ready in a scenario (`all`, `none`, `coarse`: `coarse` deep at most)
fn ready(source: &Tiles3dSource, key: u64, scenario: &str, coarse: u32) -> bool {
    match scenario {
        "all" => true,
        "coarse" => source.depth(key) <= coarse,
        _ => false,
    }
}

/// What answers a request for a tile's content
enum Answer {
    /// Its tileset's file and URL (none for a subtree in memory), read into its children
    Tileset(Vec<u8>, String),
    /// Its content, ready
    Content,
}

/// What answers a request for tile `key`'s content in a scenario; None while it stays asked
fn answer(
    source: &Tiles3dSource,
    files: &HashMap<String, Vec<u8>>,
    key: u64,
    (scenario, coarse): (&str, u32),
) -> Option<Answer> {
    match source.content(key) {
        _ if source.expandable(key) => Some(Answer::Tileset(Vec::new(), String::new())),
        Some(Content::Tileset(url)) => files.get(url).map(|bytes| Answer::Tileset(bytes.clone(), url.clone())),
        _ => ready(source, key, scenario, coarse).then_some(Answer::Content),
    }
}

/// Runs the streaming at a still view until nothing more is answered: the tilesets asked read into their tiles'
/// children (those of a file the case does not hold left asked), the contents ready given back, the others left asked
fn settle(
    streaming: &mut Streaming<()>,
    source: &mut Tiles3dSource,
    files: &HashMap<String, Vec<u8>>,
    (view, focus): (&View, Option<Focus>),
    (scenario, coarse): (&str, u32),
) {
    for _ in 0..200 {
        let read: &Tiles3dSource = source;

        streaming.update(read, &read.seen_from(view, focus), Motion::STILL, 0.0);

        let mut answered = false;

        for load in streaming.take_work().load {
            match answer(source, files, load.key, (scenario, coarse)) {
                Some(Answer::Tileset(bytes, url)) => {
                    let children = source.read(load.key, &bytes, &url).expect("a tileset read");

                    streaming.children_loaded(load.node, &*source, &children);
                }
                Some(Answer::Content) => streaming.loaded(load.node, (), 1).expect("asked"),
                None => continue,
            }
            answered = true;
        }
        if !answered {
            return;
        }
    }
    panic!("the streaming never settled");
}

/// Each node's path from the root tile (`r`, then the index among its parent's children at each level)
fn path(streaming: &Streaming<()>, node: u32) -> String {
    let tree = streaming.tree();
    let mut steps = Vec::new();
    let mut at = node;

    loop {
        let parent = tree.parent(at);

        if parent == NO_NODE || tree.key(parent) == ROOT {
            break;
        }
        steps.push((at - tree.children(parent).start).to_string());
        at = parent;
    }
    steps.push("r".to_owned());
    steps.reverse();

    steps.join(".")
}

/// The nodes' paths, as a set
fn paths(streaming: &Streaming<()>, nodes: impl IntoIterator<Item = u32>) -> BTreeSet<String> {
    nodes.into_iter().map(|node| path(streaming, node)).collect()
}

/// A list of paths of the fixture, as a set
fn set(list: &Json) -> BTreeSet<String> {
    list.as_array()
        .expect("a list")
        .iter()
        .map(|p| p.as_str().expect("a path").to_owned())
        .collect()
}

/// What the streaming selects in a scenario, as the fixture writes it
fn streamed(files: &HashMap<String, Vec<u8>>, url: &str, scenario: &Json, (max_error, coarse): (f64, u32)) -> Json {
    let mut source = Tiles3dSource::new(url);
    let mut streaming = streaming(max_error);
    let view = camera(&scenario["camera"]);
    let focus = scenario["focus"].as_array().map(|f| {
        let n = |i: usize| f[i].as_f64().expect("a number");

        Focus {
            west: n(0),
            south: n(1),
            east: n(2),
            north: n(3),
            bottom: n(4),
            top: n(5),
        }
    });
    let ready = scenario["ready"].as_str().expect("ready");

    // In a flight, its destination kept at each frame, as the layer keeps it, the tree growing toward it
    if scenario["flight"].is_null() {
        settle(&mut streaming, &mut source, files, (&view, focus), (ready, coarse));
    } else {
        let destination = camera(&scenario["flight"]);

        streaming.fly(true);
        for _ in 0..8 {
            settle(&mut streaming, &mut source, files, (&view, focus), (ready, coarse));

            let read = &source;

            streaming.keep(read, Some(&read.seen_from(&destination, focus)), usize::MAX);
        }
        settle(&mut streaming, &mut source, files, (&view, focus), (ready, coarse));
    }

    let tree = streaming.tree();
    let drawn: Vec<u32> = streaming
        .drawn()
        .iter()
        .copied()
        .filter(|&node| streaming.holds(node))
        .collect();
    let siblings: BTreeSet<u32> = streaming.siblings().iter().copied().collect();
    // The siblings the plain traversal prefetches: those whose content the scenario does not have ready (it never
    // asked for the others, held as they are)
    let prefetch = siblings
        .iter()
        .copied()
        .filter(|&node| answer(&source, files, tree.key(node), (ready, coarse)).is_none());
    let asked = (0..tree.len() as u32).filter(|&node| streaming.awaits(node) && !siblings.contains(&node));
    let focus_pending = streaming
        .wanted()
        .iter()
        .filter(|&&node| tree.has(node, HAS_CONTENT) && !streaming.holds(node))
        .filter(|&&node| {
            focus.is_some_and(|focus| focus.meets(source.volume(tree.key(node)), &isard_geodesy::body::Body::EARTH))
        })
        .count();

    json!({
        "draw": paths(&streaming, drawn.iter().copied().filter(|&n| streaming.is_wanted(n))),
        "backfill": paths(&streaming, drawn.iter().copied().filter(|&n| !streaming.is_wanted(n))),
        "request": paths(&streaming, asked),
        "prefetch": paths(&streaming, prefetch),
        "focusPending": focus_pending,
    })
}

/// What the streaming selects, as sets, from a scenario's plain selection or its `streamed` one
fn expected(scenario: &Json) -> Json {
    let kept = if scenario["streamed"].is_null() {
        scenario
    } else {
        &scenario["streamed"]
    };

    json!({
        "draw": set(&kept["draw"]),
        "backfill": set(&kept["backfill"]),
        "request": set(&kept["request"]),
        "prefetch": set(&kept["prefetch"]),
        "focusPending": kept["focusPending"],
    })
}

#[test]
fn the_streaming_selects_what_the_plain_traversal_does_or_what_the_fixture_states() {
    let mut fixture: Json = serde_json::from_slice(&std::fs::read(fixture_path()).expect("the fixture")).expect("JSON");
    let max_error = fixture["maxError"].as_f64().expect("maxError");
    let coarse = fixture["coarseDepth"].as_u64().expect("coarseDepth") as u32;
    let record = std::env::var_os("ISARD_RECORD_STREAMED").is_some();
    let mut differ = Vec::new();

    for case in fixture["cases"].as_array_mut().expect("cases") {
        let name = case["name"].as_str().expect("a name").to_owned();
        let mut files_of = HashMap::new();

        for folder in case["files"].as_array().expect("files") {
            files(
                folder[0].as_str().expect("a folder"),
                folder[1].as_str().expect("a URL"),
                &mut files_of,
            );
        }

        let url = case["files"][0][1].as_str().expect("a URL").to_owned();

        for (k, scenario) in case["scenarios"]
            .as_array_mut()
            .expect("scenarios")
            .iter_mut()
            .enumerate()
        {
            let selected = streamed(&files_of, &url, scenario, (max_error, coarse));

            if record {
                let former = json!({
                    "draw": set(&scenario["draw"]),
                    "backfill": set(&scenario["backfill"]),
                    "request": set(&scenario["request"]),
                    "prefetch": set(&scenario["prefetch"]),
                    "focusPending": scenario["focusPending"],
                });
                let object = scenario.as_object_mut().expect("a scenario");

                object.remove("streamed");
                if former != selected {
                    object.insert("streamed".to_owned(), selected.clone());
                }
            }
            if expected(scenario) != selected {
                differ.push(format!("{name} #{k}: {selected}"));
            }
        }
    }

    if record {
        std::fs::write(
            fixture_path(),
            serde_json::to_string_pretty(&fixture).expect("JSON") + "\n",
        )
        .expect("the fixture");
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// The tiles a layer draws once its error grows (a layer of splats coarser while the camera moves,
/// `MOVING_SPLATS_ERROR`): the same as at that error from the start, none held split by the finer one before (no
/// hysteresis, the plain traversal has none). The fixture's scenarios each start from nothing: they do not see it
#[test]
fn a_coarser_error_draws_what_it_draws_from_the_start() {
    let url = "https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json";
    let mut files_of = HashMap::new();

    files("lille", url, &mut files_of);

    for c in [
        json!([3.06, 50.63, 14.0, 0.0, 0.0, 1200.0, 800.0]),
        json!([3.06, 50.63, 15.5, 60.0, 30.0, 1200.0, 800.0]),
    ] {
        let view = camera(&c);
        let drawn = |streaming: &Streaming<()>| paths(streaming, streaming.drawn().iter().copied());
        let mut source = Tiles3dSource::new(url);
        let mut refined = streaming(16.0);

        settle(&mut refined, &mut source, &files_of, (&view, None), ("all", 0));
        // As the layer passes it: its error changed, the view traversed again
        refined.max_error = 32.0;
        let read = &source;

        refined.update(read, &read.seen_from(&view, None), Motion::ARRIVED, 0.0);
        settle(&mut refined, &mut source, &files_of, (&view, None), ("all", 0));

        let mut source = Tiles3dSource::new(url);
        let mut coarse = streaming(32.0);

        settle(&mut coarse, &mut source, &files_of, (&view, None), ("all", 0));
        assert_eq!(drawn(&refined), drawn(&coarse), "camera {c}");
    }
}

/// Where the rooms of a building are in its tileset
#[derive(Clone, Copy, Debug)]
enum Rooms {
    /// A child of the walls
    Child,
    /// Under a child of the walls without content
    Grouped,
    /// The root of a tileset the walls' child names
    External,
}

/// The files drawn at each of `zooms` of a building refined by `refine` into its `rooms`, a tile with a
/// `viewerRequestVolume` of 500 m
fn drawn_of_a_building_and_its_rooms(refine: &str, rooms: Rooms, zooms: [f64; 2]) -> [Vec<String>; 2] {
    let url = "https://s/tileset.json";
    let at = isard_geodesy::body::to_ecef(3.06, 50.63, 30.0);
    let sphere = |radius: f64| json!({ "sphere": [at.x, at.y, at.z, radius] });
    let tileset = |root: serde_json::Value| {
        json!({ "asset": { "version": "1.0" }, "geometricError": 500, "root": root })
            .to_string()
            .into_bytes()
    };
    let inside = json!({ "boundingVolume": sphere(20.0), "geometricError": 0, "viewerRequestVolume": sphere(500.0),
        "refine": "REPLACE", "content": { "uri": "rooms.b3dm" } });
    let child = match rooms {
        Rooms::Child => inside.clone(),
        Rooms::Grouped => json!({ "boundingVolume": sphere(20.0), "geometricError": 90, "children": [inside] }),
        Rooms::External => json!({ "boundingVolume": sphere(20.0), "geometricError": 90,
            "content": { "uri": "rooms.json" } }),
    };
    let walls = json!({ "boundingVolume": sphere(300.0), "geometricError": 100, "refine": refine,
        "content": { "uri": "walls.b3dm" }, "children": [child] });
    let files = HashMap::from([
        (url.to_owned(), tileset(walls)),
        ("https://s/rooms.json".to_owned(), tileset(inside)),
    ]);

    zooms.map(|zoom| {
        let view = camera(&json!([3.06, 50.63, zoom, 0.0, 0.0, 1200.0, 800.0]));
        let mut source = Tiles3dSource::new(url);
        let mut streaming = streaming(1.0);

        settle(&mut streaming, &mut source, &files, (&view, None), ("all", 0));
        streaming
            .drawn()
            .iter()
            .filter_map(|&node| match source.content(streaming.tree().key(node)) {
                Some(Content::Mesh(url)) => Some(url.rsplit('/').next().unwrap_or_default().to_owned()),
                _ => None,
            })
            .collect()
    })
}

/// A tile with a `viewerRequestVolume` (the rooms of a building): neither asked nor drawn while the viewer is out of
/// it, though in view and coarse for it; the walls it would replace stay until then
#[test]
fn a_tile_is_asked_once_the_viewer_stands_in_its_request_volume() {
    // From some 4 km up, then from some 150 m
    let zooms = [14.0, 19.0];

    for rooms in [Rooms::Child, Rooms::Grouped, Rooms::External] {
        assert_eq!(
            drawn_of_a_building_and_its_rooms("ADD", rooms, zooms),
            [vec!["walls.b3dm"], vec!["walls.b3dm", "rooms.b3dm"]],
            "{rooms:?}"
        );
        assert_eq!(
            drawn_of_a_building_and_its_rooms("REPLACE", rooms, zooms),
            [vec!["walls.b3dm"], vec!["rooms.b3dm"]],
            "{rooms:?}"
        );
    }
}

/// A coverage far from the camera (Bâtiments 3D seen from Paris, the box in the Ardèche, some 500 km away): the view
/// alone never reads the département's tileset; explored as the 3D Tiles layer does (`Tiles3dLayer::coverage`), it is
/// read and the coverage is its cities' boxes meeting the box
#[test]
fn a_box_far_from_the_camera_gets_its_coverage() {
    let url = "https://prd-ign-mut-bat3.s3.sbg.io.cloud.ovh.net/tileset.json";
    let mut files_by_url = HashMap::new();

    files("batiments-3d", url, &mut files_by_url);

    let view = camera(&json!([2.35, 48.85, 15.0, 0.0, 0.0, 1200.0, 800.0]));
    let mut source = Tiles3dSource::new(url);
    let mut streaming = streaming(16.0);
    let area = [4.539, 44.807, 4.543, 44.811];
    let run = |source: &mut Tiles3dSource, streaming: &mut Streaming<()>, explore: bool| {
        for now in 0..8 {
            let asked = [area];

            if explore {
                streaming.explore(&*source, |key| source.meets_any(key, &asked), COVERAGE_LEVELS);
            }
            streaming.update(
                &*source,
                &source.seen_from(&view, None),
                Motion {
                    changed: now == 0,
                    moving: false,
                },
                f64::from(now),
            );
            for load in streaming.take_work().load {
                if let Some(Content::Tileset(url)) = source.content(load.key)
                    && let Some(bytes) = files_by_url.get(url)
                {
                    let url = url.clone();
                    let children = source.read(load.key, bytes, &url).expect("a tileset");

                    streaming.children_loaded(load.node, &*source, &children);
                }
            }
        }
    };

    // The view alone: the root tileset read, not the Ardèche's
    run(&mut source, &mut streaming, false);
    assert_eq!(source.coverage(&streaming, area), None);

    run(&mut source, &mut streaming, true);

    let coverage = source.coverage(&streaming, area).expect("its tilesets read");
    // One city of the Ardèche's tileset, by its box's corners (`3dtiles_global/tileset.json`, its 83rd child)
    let expected = [4.489_575, 44.775_271, 4.592_421, 44.842_820];

    assert_eq!(coverage.len(), 4, "{coverage:?}");
    assert!(
        coverage.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5),
        "{coverage:?}"
    );
}
