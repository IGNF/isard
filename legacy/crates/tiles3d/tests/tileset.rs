//! What reading a tileset gives (`tileset::Tree::add`), against its characterization (`tests/fixtures/tileset-read.json`,
//! recorded on the tree's own reading before it moved to `isard_layers::city::tiles3d`, slice 20): for real tilesets
//! (`isard-layers`' `data/tiles3d/tilesets`: the root of the IGN's Bâtiments 3D and one of its external tilesets, the
//! Lille photomesh, `CesiumGS`'s sparse implicit quadtree and octree with their subtree files), each tile's bounding
//! sphere, oriented box, geometric error, refinement, contents, transform, up axis, depth and children, once every
//! file the case holds is grafted. `ISARD_RECORD_TILESET=1` writes the fixture again.

use isard_tiles3d::tileset::{Content, Tree};
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

fn root() -> String {
    format!("{}/../../..", env!("CARGO_MANIFEST_DIR"))
}

/// The cases, as the fixture names them: a name, which is also the folder of its files in `data/tiles3d/tilesets`, and
/// the tileset's URL
const CASES: [(&str, &str); 4] = [
    (
        "batiments-3d",
        "https://prd-ign-mut-bat3.s3.sbg.io.cloud.ovh.net/tileset.json",
    ),
    (
        "lille",
        "https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json",
    ),
    (
        "sparse-implicit-quadtree",
        "https://raw.githubusercontent.com/CesiumGS/3d-tiles-samples/main/1.1/SparseImplicitQuadtree/tileset.json",
    ),
    (
        "sparse-implicit-octree",
        "https://raw.githubusercontent.com/CesiumGS/3d-tiles-samples/main/1.1/SparseImplicitOctree/tileset.json",
    ),
];

/// The files of a case's folder by their URL: the folder mirrors the server, its `tileset.json` at the tileset's URL
fn files(name: &str, url: &str) -> HashMap<String, Vec<u8>> {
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

    found
        .into_iter()
        .map(|(relative, path)| {
            (
                isard_core::data::url::resolve_signed(url, &relative),
                std::fs::read(path).expect("a file"),
            )
        })
        .collect()
}

/// A content as the fixture writes it
fn content(content: &Content) -> Option<String> {
    match content {
        Content::None => None,
        Content::Mesh(url) => Some(format!("mesh {url}")),
        Content::Tileset(url) => Some(format!("tileset {url}")),
        Content::Unsupported => Some("unsupported".into()),
    }
}

/// The tree of a case, every file it holds grafted: the first tile (by index) that is a placeholder whose subtree is
/// in memory, or whose content is one of the files, grafted at a time
fn grown(name: &str, url: &str) -> Tree {
    let files = files(name, url);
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

    tree
}

/// The tiles of a tree as the fixture writes them: its nodes but the companions (their contents with their tile's),
/// the children by tile
fn tiles(tree: &Tree) -> Vec<Json> {
    let companions: HashSet<usize> = tree.nodes.iter().flat_map(|n| n.companions.iter().copied()).collect();
    let kept: Vec<usize> = (0..tree.nodes.len()).filter(|i| !companions.contains(i)).collect();
    let tile_of: HashMap<usize, usize> = kept.iter().enumerate().map(|(t, &n)| (n, t)).collect();

    kept.iter()
        .map(|&i| {
            let node = &tree.nodes[i];
            let contents: Vec<String> = std::iter::once(&node.content)
                .chain(node.companions.iter().map(|&c| &tree.nodes[c].content))
                .filter_map(content)
                .collect();
            let bounds = node.bounds.map(|b| {
                json!({
                    "center": b.geodetic.to_array(),
                    "axes": b.axes.map(|a| a.to_array()),
                })
            });
            let transform = (node.transform != glam::DMat4::IDENTITY).then(|| node.transform.to_cols_array());

            json!({
                "center": node.center.to_array(),
                "radius": node.radius,
                "error": node.error,
                "replace": node.replace,
                "yUp": node.y_up,
                "depth": node.depth,
                "contents": contents,
                "children": node.children.iter().map(|c| tile_of[c]).collect::<Vec<_>>(),
                "box": bounds,
                "transform": transform,
            })
        })
        .collect()
}

const ABOUT: &str = "What reading a 3D Tiles tileset gives, recorded on isard_tiles3d::tileset::Tree::add at main 769a3050 \
(legacy/crates/tiles3d/tests/tileset.rs) before the reading moved to isard_layers::city::tiles3d (slice 20): real \
tilesets of crates/domain/layers/data/tiles3d/tilesets, every file a case holds grafted (the first tile by index whose \
content is one of them, or an implicit placeholder whose subtree is in memory, at a time). Each tile in the tree's \
order (a tile's other contents with it), its bounding sphere (ECEF), its oriented box (longitude, latitude, height of \
its center, half-axes east, north, up), its geometric error, refinement, contents (resolved), transform (null: \
identity), glTF up axis, depth and children (tile indices). Read by legacy/crates/tiles3d/tests/tileset.rs and \
crates/domain/layers/tests/tiles3d_tileset.rs. Numbers compared within `tolerance` (relative, with an absolute floor): \
the volumes go through sines and cosines, whose last bits differ between platforms.";

/// The fixture: each case's tiles, one line each
fn record(cases: &[(&str, &str, Vec<Json>)]) -> String {
    let mut out = format!(
        "{{\"about\": {}, \"tolerance\": {{\"relative\": 1e-9, \"absolute\": 1e-9}}, \"cases\": [\n",
        Json::from(ABOUT)
    );

    for (k, (name, url, tiles)) in cases.iter().enumerate() {
        let _ = writeln!(
            out,
            "{{\"name\": {}, \"url\": {}, \"tiles\": [",
            Json::from(*name),
            Json::from(*url)
        );
        out.push_str(&tiles.iter().map(Json::to_string).collect::<Vec<_>>().join(",\n"));
        out.push_str(if k + 1 < cases.len() { "\n]},\n" } else { "\n]}\n" });
    }
    out.push_str("]}\n");

    out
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
    let got: Vec<(&str, &str, Vec<Json>)> = CASES
        .into_iter()
        .map(|(name, url)| (name, url, tiles(&grown(name, url))))
        .collect();

    if std::env::var_os("ISARD_RECORD_TILESET").is_some() {
        std::fs::write(&path, record(&got)).expect("the fixture written");
    }

    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(&path).expect("the fixture")).expect("JSON");
    let tolerance = &fixture["tolerance"];

    for (case, (name, _, tiles)) in fixture["cases"].as_array().expect("cases").iter().zip(&got) {
        assert_eq!(case["name"], json!(name));

        let expected = case["tiles"].as_array().expect("tiles");

        assert_eq!(expected.len(), tiles.len(), "{name}: tiles");
        for (i, (e, t)) in expected.iter().zip(tiles).enumerate() {
            if let Some(d) = difference(e, t, tolerance, &format!("{name} tile {i}")) {
                panic!("{d}");
            }
        }
    }
}
