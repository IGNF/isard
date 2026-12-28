//! What reading a tileset gives (`city::tiles3d::{tileset, volume, implicit}`), against what is recorded in
//! `tests/fixtures/tileset-read.json` (`ISARD_RECORD_TILESETS=1` writes its tiles again after an intended change): for real tilesets (`data/tiles3d/tilesets`: the root of the IGN's Bâtiments 3D and one of
//! its external tilesets, the Lille photomesh, `CesiumGS`'s sparse implicit quadtree and octree with their subtree
//! files), each tile's bounding sphere, oriented box, geometric error, refinement, contents, transform, up axis, depth
//! and children, once every file the case holds is grafted the way the tree grafts them (an external tileset under its
//! tile, a subtree's tiles under their placeholder, which is then empty).

#[expect(dead_code, reason = "the recordings' gunzip is not used here")]
mod common;

use common::root;
use glam::DMat4;
use isard_layers::city::tiles3d::implicit::Placeholder;
use isard_layers::city::tiles3d::tileset::{Content, Inherited, Tile, read};
use isard_system::url::resolve_signed;
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;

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
    let mut tiles = Vec::new();

    read(&files[url], url, &Inherited::ROOT, &mut tiles).expect("the tileset");

    let mut grafted = HashSet::new();

    loop {
        let next = (0..tiles.len()).filter(|i| !grafted.contains(i)).find_map(|i| {
            let tile: &Tile = &tiles[i];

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

        let below = if let Some(placeholder) = tiles[at].implicit.take() {
            tiles[at].contents.clear();
            placeholder.expand(bytes, &url, &mut tiles).expect("a subtree")
        } else {
            let parent = &tiles[at];
            let inherited = Inherited {
                transform: parent.transform,
                replace: parent.replace,
                depth: parent.depth + 1,
            };

            Some(read(bytes, &url, &inherited, &mut tiles).expect("an external tileset"))
        };

        if let Some(below) = below {
            tiles[at].children.push(below);
        }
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
            "center": b.center.to_array(),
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

/// The fixture `text` with the tiles this crate reads, a tile a line
fn recorded_again(text: &str) -> String {
    let fixture: Json = serde_json::from_str(text).expect("JSON");
    // What it says of itself, up to its cases
    let about = text.lines().next().expect("a first line");
    let cases: Vec<String> = fixture["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|case| {
            let (name, url) = (&case["name"], &case["url"]);
            let tiles = grown(name.as_str().expect("a name"), url.as_str().expect("a URL"));
            let tiles: Vec<String> = tiles.iter().map(|tile| written(tile).to_string()).collect();

            format!(
                "{{\"name\": {name}, \"url\": {url}, \"tiles\": [\n{}\n]}}",
                tiles.join(",\n")
            )
        })
        .collect();

    format!("{about}\n{}\n]}}\n", cases.join(",\n"))
}

#[test]
fn real_tilesets_read_as_recorded() {
    let path = format!("{}/tests/fixtures/tileset-read.json", root());
    let text = std::fs::read_to_string(&path).expect("the fixture");
    let text = if std::env::var_os("ISARD_RECORD_TILESETS").is_some() {
        let text = recorded_again(&text);

        std::fs::write(&path, &text).expect("the fixture written");
        text
    } else {
        text
    };
    let fixture: Json = serde_json::from_str(&text).expect("JSON");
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
