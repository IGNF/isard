//! Benchmarks of the hot paths of `isard-tiles3d`: the selection of a large tileset tree, and real tilesets added to
//! the tree (decoding a tile: `isard-layers`' `benches/tiles3d.rs`). `cargo bench -p isard-tiles3d`

use criterion::{Criterion, criterion_group, criterion_main};
use isard_core::loading::Readiness;
use isard_map::camera::Camera;
use isard_tiles3d::tileset::{self, Tree};
use std::fmt::Write;
use std::hint::black_box;

/// A quadtree tile over a region (radians) and its children down to `depth`
fn region_tile(region: [f64; 4], error: f64, depth: u32, out: &mut String) {
    let [w, s, e, n] = region;

    let _ = write!(
        out,
        r#"{{"boundingVolume":{{"region":[{w},{s},{e},{n},0,120]}},"geometricError":{error},"content":{{"uri":"t.glb"}}"#
    );

    if depth > 0 {
        out.push_str(r#","children":["#);

        let (mx, my) = (f64::midpoint(w, e), f64::midpoint(s, n));

        for (k, child) in [[w, s, mx, my], [mx, s, e, my], [w, my, mx, n], [mx, my, e, n]]
            .into_iter()
            .enumerate()
        {
            if k > 0 {
                out.push(',');
            }

            region_tile(child, error / 2.0, depth - 1, out);
        }
        out.push(']');
    }
    out.push('}');
}

fn tree_selection(c: &mut Criterion) {
    // 5,461 tiles (7 levels) over 40 km around Lille
    let (lon, lat) = (3.06f64.to_radians(), 50.63f64.to_radians());
    let half = 0.003;
    let mut root = String::new();

    region_tile([lon - half, lat - half, lon + half, lat + half], 256.0, 6, &mut root);

    let json = format!(r#"{{"asset":{{"version":"1.1"}},"geometricError":512,"root":{root}}}"#);
    let mut tree = Tree::default();
    let root = tree
        .add(json.as_bytes(), "https://example.org/tileset.json", None)
        .expect("tileset");
    let mut group = c.benchmark_group("tileset::select");

    for (name, zoom, pitch) in [("z13", 13.0, 0.0), ("z16 tilted", 16.0, 60.0)] {
        let mut camera = Camera::new(3.06, 50.63, zoom);

        camera.width = 1920.0;
        camera.height = 1080.0;
        camera.pitch = pitch;

        let view = camera.view();

        group.bench_function(name, |b| {
            b.iter(|| tileset::select(&tree, root, black_box(&view), 16.0, &|_| Readiness::Ready));
        });
    }

    group.finish();
}

/// A file of `isard-layers`' `data/tiles3d/tilesets`
fn tileset_file(path: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../../../crates/domain/layers/data/tiles3d/tilesets/{path}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("a tileset file")
}

/// Real tilesets added to a tree: the root of the IGN's Bâtiments 3D (97 tiles, boxes), the Lille photomesh (1,059
/// tiles, spheres), `CesiumGS`'s sparse implicit quadtree grown from its 9 subtree files
fn tree_add(c: &mut Criterion) {
    let mut group = c.benchmark_group("tileset::add");

    for (name, file, url) in [
        (
            "batiments-3d",
            "batiments-3d/tileset.json",
            "https://prd-ign-mut-bat3.s3.sbg.io.cloud.ovh.net/tileset.json",
        ),
        (
            "lille",
            "lille/tileset.json",
            "https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json",
        ),
    ] {
        let json = tileset_file(file);

        group.bench_function(name, |b| {
            b.iter(|| Tree::default().add(black_box(&json), url, None).expect("tileset"));
        });
    }

    let base = "https://example.org/quadtree/";
    let json = tileset_file("sparse-implicit-quadtree/tileset.json");
    let subtrees: Vec<(String, Vec<u8>)> = std::fs::read_dir(format!(
        "{}/../../../crates/domain/layers/data/tiles3d/tilesets/sparse-implicit-quadtree/subtrees",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("the subtrees")
    .map(|entry| {
        let name = entry.expect("a subtree").file_name().to_string_lossy().into_owned();

        (
            format!("{base}subtrees/{name}"),
            tileset_file(&format!("sparse-implicit-quadtree/subtrees/{name}")),
        )
    })
    .collect();

    group.bench_function("implicit quadtree", |b| {
        b.iter(|| {
            let mut tree = Tree::default();

            tree.add(&json, &format!("{base}tileset.json"), None).expect("tileset");

            let mut next = 0;

            // Each placeholder whose subtree file is there, in the order the tree grows
            while next < tree.nodes.len() {
                if let tileset::Content::Tileset(url) = &tree.nodes[next].content
                    && let Some((url, bytes)) = subtrees.iter().find(|(u, _)| u == url)
                {
                    let url = url.clone();

                    tree.add(bytes, &url, Some(next)).expect("subtree");
                }
                next += 1;
            }

            tree
        });
    });

    group.finish();
}

criterion_group!(benches, tree_selection, tree_add);
criterion_main!(benches);
