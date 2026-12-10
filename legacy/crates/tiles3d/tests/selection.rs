//! What the former traversal of a tileset selects (`tileset::select_into`), recorded before it moves to
//! `graphic-engine::streaming` (slice 20.3): for real tilesets (`isard-layers`' `data/tiles3d/tilesets`: the root of the
//! IGN's Bâtiments 3D and one of its external tilesets, the Lille photomesh, `CesiumGS`'s sparse implicit quadtree and
//! octree placed over Lille, a tile with several contents), seen from recorded cameras with the tiles' contents all
//! ready, none ready, or the coarse ones only, a focus box and a flight: the tiles drawn, those standing in, the tiles
//! asked in their order, the siblings out of view prefetched. `ISARD_RECORD_SELECTION=1` writes the fixture
//! (`tests/fixtures/tiles3d-selection.json`), read by `isard-layers`' `tests/tiles3d_selection.rs`.

use isard_core::loading::Readiness;
use isard_map::camera::{Camera, View};
use isard_tiles3d::tileset::{Content, Focus, Refinement, Scratch, Selection, Tree, select_into};
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};

fn root() -> String {
    format!("{}/../../..", env!("CARGO_MANIFEST_DIR"))
}

/// The files of a folder of `data/tiles3d/tilesets` by their URL: the folder mirrors the server
fn files(name: &str, url: &str, out: &mut HashMap<String, Vec<u8>>) {
    fn walk(folder: &std::path::Path, relative: &str, out: &mut Vec<(String, std::path::PathBuf)>) {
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
        std::path::Path::new(&format!("{}/crates/domain/layers/data/tiles3d/tilesets/{name}", root())),
        "",
        &mut found,
    );
    for (relative, path) in found {
        out.insert(
            isard_core::data::url::resolve_signed(url, &relative),
            std::fs::read(path).expect("a file"),
        );
    }
}

/// The tree of a case, every file it holds grafted (the first tile by index whose subtree is in memory, or whose
/// content is one of the files, at a time), and which tiles were grafted
fn grown(files: &HashMap<String, Vec<u8>>, url: &str) -> (Tree, HashSet<usize>) {
    let mut tree = Tree::default();

    tree.add(&files[url], url, None).expect("the tileset");

    let mut grafted = HashSet::new();

    loop {
        let next = (0..tree.nodes.len()).filter(|i| !grafted.contains(i)).find_map(|i| {
            if tree.expandable(i) {
                return Some((i, None));
            }
            match &tree.nodes[i].content {
                Content::Tileset(file) if file != url => files.get(file).map(|bytes| (i, Some((file.clone(), bytes)))),
                _ => None,
            }
        });
        let Some((tile, file)) = next else {
            break;
        };

        grafted.insert(tile);
        match file {
            Some((url, bytes)) => tree.add(bytes, &url, Some(tile)),
            None => tree.add(&[], "", Some(tile)),
        }
        .expect("a file grafted");
    }

    (tree, grafted)
}

/// Each tile's path from the root tile (`r`, then the index among its parent's children at each level); a companion
/// (another content of a tile) has its tile's
fn paths(tree: &Tree) -> Vec<String> {
    let mut paths = vec![String::new(); tree.nodes.len()];
    let mut stack = vec![(0, "r".to_owned())];

    while let Some((node, path)) = stack.pop() {
        for &companion in &tree.nodes[node].companions {
            paths[companion].clone_from(&path);
        }
        for (k, &child) in tree.nodes[node].children.iter().enumerate() {
            stack.push((child, format!("{path}.{k}")));
        }
        paths[node] = path;
    }

    paths
}

/// A camera as the fixture writes it: longitude, latitude, zoom, pitch, bearing, then the screen's width and height
fn camera(c: [f64; 7]) -> View {
    let [lon, lat, zoom, pitch, bearing, width, height] = c;
    let mut camera = Camera::new(lon, lat, zoom);

    camera.width = width;
    camera.height = height;
    camera.set_view(lon, lat, zoom, pitch, bearing);
    camera.view()
}

/// A scenario: the camera, which contents are ready (`all`, `none`, or `coarse`: those `COARSE` deep at most), a focus
/// box, a flight's destination
struct Scenario {
    camera: [f64; 7],
    ready: &'static str,
    focus: Option<[f64; 6]>,
    flight: Option<[f64; 7]>,
}

/// The depth of the coarse tiles ready in the `coarse` scenarios
const COARSE: u32 = 2;
/// The threshold of the error on screen (CSS pixels), the layers' default
const MAX_ERROR: f64 = 16.0;

fn scenario(camera: [f64; 7], ready: &'static str) -> Scenario {
    Scenario {
        camera,
        ready,
        focus: None,
        flight: None,
    }
}

/// The cases: a name, the folders of its files with their URLs (the first one the tileset's), its scenarios
/// A case: its name, its files (URL, path), its scenarios
type Case = (&'static str, Vec<(&'static str, &'static str)>, Vec<Scenario>);

fn cases() -> Vec<Case> {
    let lille = |zoom, pitch, bearing| [3.06, 50.63, zoom, pitch, bearing, 1200.0, 800.0];
    let quadtree = (
        "sparse-implicit-quadtree",
        "https://raw.githubusercontent.com/CesiumGS/3d-tiles-samples/main/1.1/SparseImplicitQuadtree/tileset.json",
    );
    let octree = (
        "sparse-implicit-octree",
        "https://raw.githubusercontent.com/CesiumGS/3d-tiles-samples/main/1.1/SparseImplicitOctree/tileset.json",
    );
    let mut lille_scenarios = Vec::new();

    for camera in [
        [3.03, 50.63, 11.0, 0.0, 0.0, 1200.0, 800.0],
        lille(14.0, 0.0, 0.0),
        lille(16.0, 60.0, 30.0),
        lille(17.5, 45.0, -60.0),
    ] {
        for ready in ["all", "none", "coarse"] {
            lille_scenarios.push(scenario(camera, ready));
        }
    }
    lille_scenarios.push(Scenario {
        focus: Some([3.055, 50.625, 3.065, 50.635, -100.0, 300.0]),
        ..scenario([3.03, 50.63, 11.0, 0.0, 0.0, 1200.0, 800.0], "coarse")
    });
    lille_scenarios.push(Scenario {
        flight: Some(lille(17.0, 50.0, 0.0)),
        ..scenario([3.03, 50.63, 11.0, 0.0, 0.0, 1200.0, 800.0], "coarse")
    });

    // Over each tiling (4 km wide, its finest error a metre): the quadtree's tiles with content are its finest only,
    // along its diagonal
    let implicit = |lon, lat, zooms: [f64; 3]| {
        let [far, tilted, near] = zooms;

        [
            [lon, lat, far, 0.0, 0.0, 1200.0, 800.0],
            [lon, lat, tilted, 50.0, 20.0, 1200.0, 800.0],
            [lon, lat, near, 0.0, 0.0, 1200.0, 800.0],
        ]
        .into_iter()
        .flat_map(|camera| ["all", "none", "coarse"].map(|ready| scenario(camera, ready)))
        .collect::<Vec<_>>()
    };
    let batiments = [
        [2.5, 46.5, 6.0, 0.0, 0.0, 1200.0, 800.0],
        [4.36, 44.83, 9.0, 0.0, 0.0, 1200.0, 800.0],
        [4.36, 44.83, 12.0, 60.0, 0.0, 1920.0, 1080.0],
    ]
    .into_iter()
    .flat_map(|camera| ["all", "none"].map(|ready| scenario(camera, ready)))
    .collect();
    let several = [lille(13.0, 0.0, 0.0), lille(15.0, 0.0, 0.0), lille(16.0, 0.0, 0.0)]
        .into_iter()
        .flat_map(|camera| ["all", "none", "coarse"].map(|ready| scenario(camera, ready)))
        .collect();

    vec![
        (
            "lille",
            vec![(
                "lille",
                "https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json",
            )],
            lille_scenarios,
        ),
        (
            "batiments-3d",
            vec![(
                "batiments-3d",
                "https://prd-ign-mut-bat3.s3.sbg.io.cloud.ovh.net/tileset.json",
            )],
            batiments,
        ),
        (
            "lille-quadtree",
            vec![
                ("lille-quadtree", "https://example.org/lille-quadtree/tileset.json"),
                quadtree,
            ],
            implicit(3.098, 50.6306, [20.0, 20.5, 21.0]),
        ),
        (
            "lille-octree",
            vec![
                ("lille-octree", "https://example.org/lille-octree/tileset.json"),
                octree,
            ],
            implicit(3.088, 50.648, [15.0, 16.5, 18.0]),
        ),
        (
            "several-contents",
            vec![("several-contents", "https://example.org/several/tileset.json")],
            several,
        ),
    ]
}

/// The tiles of `list` by path, each once, in their order
fn by_path(list: &[usize], paths: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();

    list.iter()
        .map(|&i| paths[i].clone())
        .filter(|path| seen.insert(path.clone()))
        .collect()
}

/// What the former traversal selects in a scenario, as the 3D Tiles layer of the engine ran it: a flight's view
/// first, then its destination's requests after them
fn select(tree: &Tree, grafted: &HashSet<usize>, scenario: &Scenario) -> Selection {
    let ready = |i: usize| {
        let node = &tree.nodes[i];

        match &node.content {
            Content::None | Content::Unsupported => Readiness::Empty,
            Content::Tileset(_) if grafted.contains(&i) => Readiness::Empty,
            Content::Tileset(_) => Readiness::Pending,
            Content::Mesh(_) => match scenario.ready {
                "all" => Readiness::Ready,
                "coarse" if node.depth <= COARSE => Readiness::Ready,
                _ => Readiness::Pending,
            },
        }
    };
    let focus = scenario.focus.map(|[west, south, east, north, bottom, top]| Focus {
        west,
        south,
        east,
        north,
        bottom,
        top,
    });
    let refinement = Refinement {
        max_error: MAX_ERROR,
        focus,
        flight: scenario.flight.is_some(),
    };
    let mut selection = Selection::default();

    select_into(
        tree,
        0,
        &camera(scenario.camera),
        refinement,
        &ready,
        &mut selection,
        &mut Scratch::default(),
    );
    if let Some(destination) = scenario.flight {
        let mut at = Selection::default();
        let refinement = Refinement {
            flight: false,
            ..refinement
        };

        select_into(
            tree,
            0,
            &camera(destination),
            refinement,
            &ready,
            &mut at,
            &mut Scratch::default(),
        );

        let asked: HashSet<usize> = selection.request.iter().copied().collect();

        selection
            .request
            .extend(at.request.iter().filter(|i| !asked.contains(i)));
    }

    selection
}

const ABOUT: &str = "What the former 3D Tiles traversal selects, recorded on isard_tiles3d::tileset::select_into at \
main 8958a1ee (legacy/crates/tiles3d/tests/selection.rs) before it moved to graphic-engine::streaming (slice 20.3): real \
tilesets of crates/domain/layers/data/tiles3d/tilesets (the first folder of a case at the tileset's URL, every file \
grafted), seen from each camera (longitude, latitude, zoom, pitch, bearing, width, height) at an error of 16 CSS pixels, \
the meshes all ready, none, or those of depth 2 at most (coarse); a focus box (west, south, east, north, bottom, top), \
a flight's destination (its requests after the view's). Tiles by their path from the root tile (r, then the index among \
the children at each level; a tile's several contents as one). draw: the tiles drawn; backfill: those standing in for \
their children still loading, the deepest first; request: the tiles asked, in their order; prefetch: the siblings out \
of view loaded when there is room; focusPending: the requests of tiles in the focus box.";

#[test]
fn the_former_traversal_is_recorded() {
    let mut recorded = Vec::new();

    for (name, folders, scenarios) in cases() {
        let mut files_of = HashMap::new();

        for (folder, url) in &folders {
            files(folder, url, &mut files_of);
        }

        let (tree, grafted) = grown(&files_of, folders[0].1);
        let paths = paths(&tree);
        let selections: Vec<Json> = scenarios
            .iter()
            .map(|scenario| {
                let selection = select(&tree, &grafted, scenario);

                json!({
                    "camera": scenario.camera,
                    "ready": scenario.ready,
                    "focus": scenario.focus,
                    "flight": scenario.flight,
                    "draw": by_path(&selection.draw, &paths),
                    "backfill": by_path(&selection.backfill, &paths),
                    "request": by_path(&selection.request, &paths),
                    "prefetch": by_path(&selection.prefetch, &paths),
                    "focusPending": selection.focus_pending,
                })
            })
            .collect();

        assert!(
            selections
                .iter()
                .any(|s| !s["draw"].as_array().is_some_and(Vec::is_empty)
                    || !s["request"].as_array().is_some_and(Vec::is_empty)),
            "{name}: nothing selected"
        );
        recorded.push(json!({
            "name": name,
            "files": folders.iter().map(|(folder, url)| json!([folder, url])).collect::<Vec<_>>(),
            "scenarios": selections,
        }));
    }

    let fixture = json!({ "about": ABOUT, "maxError": MAX_ERROR, "coarseDepth": COARSE, "cases": recorded });
    let path = format!("{}/tests/fixtures/tiles3d-selection.json", root());

    if std::env::var_os("ISARD_RECORD_SELECTION").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(&fixture).expect("JSON") + "\n").expect("the fixture");
    }

    let kept: Json = serde_json::from_slice(&std::fs::read(&path).expect("the fixture")).expect("JSON");

    assert_eq!(kept["cases"], fixture["cases"]);
}
