//! What reading a tileset gives (`city::tiles3d::{tileset, volume, implicit}`), against its characterization
//! (`tests/fixtures/tileset-read.json`, recorded on the former `isard_tiles3d::tileset::Tree::add` before the reading
//! moved here, slice 20): for real tilesets (`data/tiles3d/tilesets`: the root of the IGN's Bâtiments 3D and one of
//! its external tilesets, the Lille photomesh, `CesiumGS`'s sparse implicit quadtree and octree with their subtree
//! files), each tile's bounding sphere, oriented box, geometric error, refinement, contents, transform, up axis, depth
//! and children, once every file the case holds is grafted the way the tree grafts them (an external tileset under its
//! tile, a subtree's tiles under their placeholder, which is then empty).

use glam::DMat4;
use isard_layers::city::tiles3d::implicit::Placeholder;
use isard_layers::city::tiles3d::tileset::{Content, Inherited, Tile, read};
use isard_system::url::resolve_signed;
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;

fn root() -> String {
    format!("{}/../../..", env!("CARGO_MANIFEST_DIR"))
}

/// The files of a case's folder in `data/tiles3d/tilesets` by their URL: the folder mirrors the server, its
/// `tileset.json` at the tileset's URL
fn files(name: &str, url: &str) -> HashMap<String, Vec<u8>> {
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
    let folder = format!("{}/data/tiles3d/tilesets/{name}", env!("CARGO_MANIFEST_DIR"));

    walk(Path::new(&folder), "", &mut found);

    found
        .into_iter()
        .map(|(relative, path)| (resolve_signed(url, &relative), std::fs::read(path).expect("a file")))
        .collect()
}

/// The tiles of a case, every file it holds grafted: the first tile (by index) that is a placeholder whose subtree is
/// in memory, or whose content is one of the files, grafted at a time; the grafted tiles appended, the first one a
/// child of the tile grafted under
fn grown(name: &str, url: &str) -> Vec<Tile> {
    let files = files(name, url);
    let mut tiles = read(&files[url], url, &Inherited::ROOT).expect("the tileset");
    let mut grafted = HashSet::new();

    loop {
        let next = (0..tiles.len()).filter(|i| !grafted.contains(i)).find_map(|i| {
            let tile = &tiles[i];

            if tile.implicit.as_ref().is_some_and(Placeholder::in_memory) {
                return Some((i, None));
            }
            match tile.contents.first() {
                Some(Content::Tileset(file)) if file != url => {
                    files.get(file).map(|bytes| (i, Some((file.clone(), bytes.as_slice()))))
                }
                _ => None,
            }
        });
        let Some((at, file)) = next else {
            break;
        };
        let (url, bytes) = file.unwrap_or((String::new(), &[]));

        grafted.insert(at);

        let more = if let Some(placeholder) = tiles[at].implicit.take() {
            tiles[at].contents.clear();
            placeholder.expand(bytes, &url).expect("a subtree")
        } else {
            let parent = &tiles[at];
            let inherited = Inherited {
                transform: parent.transform,
                replace: parent.replace,
                depth: parent.depth + 1,
            };

            read(bytes, &url, &inherited).expect("an external tileset")
        };
        let first = tiles.len();

        if !more.is_empty() {
            tiles[at].children.push(first);
        }
        tiles.extend(more.into_iter().map(|mut tile| {
            tile.children.iter_mut().for_each(|c| *c += first);

            tile
        }));
    }

    tiles
}

/// A tile as the fixture writes it
fn written(tile: &Tile) -> Json {
    let contents: Vec<String> = tile
        .contents
        .iter()
        .map(|content| match content {
            Content::Mesh(url) => format!("mesh {url}"),
            Content::Tileset(url) => format!("tileset {url}"),
            Content::Unsupported => "unsupported".into(),
        })
        .collect();
    let bounds = tile.bounds.map(|b| {
        json!({
            "center": b.geodetic.to_array(),
            "axes": b.axes.map(|a| a.to_array()),
        })
    });

    json!({
        "center": tile.center.to_array(),
        "radius": tile.radius,
        "error": tile.error,
        "replace": tile.replace,
        "yUp": tile.y_up,
        "depth": tile.depth,
        "contents": contents,
        "children": tile.children,
        "box": bounds,
        "transform": (tile.transform != DMat4::IDENTITY).then(|| tile.transform.to_cols_array()),
    })
}

/// Whether two numbers agree within the fixture's tolerance
fn close(a: f64, b: f64, tolerance: &Json) -> bool {
    let relative = tolerance["relative"].as_f64().unwrap_or(0.0);
    let absolute = tolerance["absolute"].as_f64().unwrap_or(0.0);

    (a - b).abs() <= absolute.max(relative * a.abs().max(b.abs()))
}

/// The first place two values differ (numbers within the tolerance), as a path
fn difference(expected: &Json, got: &Json, tolerance: &Json, path: &str) -> Option<String> {
    match (expected, got) {
        (Json::Number(a), Json::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or(f64::NAN), b.as_f64().unwrap_or(f64::NAN));

            (!close(a, b, tolerance)).then(|| format!("{path}: expected {a}, got {b}, off by {}", (a - b).abs()))
        }
        (Json::Array(a), Json::Array(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .enumerate()
            .find_map(|(i, (a, b))| difference(a, b, tolerance, &format!("{path}[{i}]"))),
        (Json::Object(a), Json::Object(b)) if a.len() == b.len() => a
            .iter()
            .find_map(|(k, v)| difference(v, b.get(k).unwrap_or(&Json::Null), tolerance, &format!("{path}.{k}"))),
        _ => (expected != got).then(|| format!("{path}: expected {expected}, got {got}")),
    }
}

#[test]
fn real_tilesets_read_as_recorded() {
    let path = format!("{}/tests/fixtures/tileset-read.json", root());
    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON");
    let tolerance = &fixture["tolerance"];
    let cases = fixture["cases"].as_array().expect("cases");

    assert_eq!(cases.len(), 4);
    for case in cases {
        let name = case["name"].as_str().expect("a name");
        let url = case["url"].as_str().expect("a URL");
        let expected = case["tiles"].as_array().expect("tiles");
        let tiles = grown(name, url);

        assert_eq!(expected.len(), tiles.len(), "{name}: tiles");
        for (i, (e, tile)) in expected.iter().zip(&tiles).enumerate() {
            if let Some(d) = difference(e, &written(tile), tolerance, &format!("{name} tile {i}")) {
                panic!("{d}");
            }
        }
    }
}
