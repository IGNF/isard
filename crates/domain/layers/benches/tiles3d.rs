//! Benchmarks of reading a 3D tile's content (`city::tiles3d::content`): a b3dm, a pnts, an i3dm, a cmpt (the
//! `CesiumGS` samples and a tile of the Lille photomesh) and a SOG file of 4,096 splats written here (the glTF and
//! meshopt decoding: `isard-graphic-engine`'s `benches/formats.rs`); and of reading a tileset (`city::tiles3d::tileset`):
//! the root of the IGN's Bâtiments 3D, the Lille photomesh, `CesiumGS`'s sparse implicit quadtree expanded from its
//! subtree files; and of a traversal of a tileset by the streaming (`graphic-engine::streaming` over
//! `city::tiles3d::source`, measured by `map::camera::volumes`), every content loaded: a quadtree of 5,461 tiles over
//! Lille seen from above and tilted, the Lille photomesh tilted (the former `tileset::select` of `isard-tiles3d`'s
//! bench, on the same trees). `cargo bench -p isard-layers --features instanced,sog --bench tiles3d`. The JSON is read
//! here with serde's `float_roundtrip` (a dev-dependency of the crate), slower than the engines' reading.

#[path = "../tests/tiles3d/sog_file.rs"]
mod sog_file;

use criterion::{Criterion, criterion_group, criterion_main};
use glam::DMat4;
use isard_graphic_engine::spatial::CHILDREN_IN_CONTENT;
use isard_graphic_engine::streaming::{Policy, SIBLINGS, Streaming};
use isard_layers::city::tiles3d::content::decode;
use isard_layers::city::tiles3d::source::{ROOT, Tiles3dSource};
use isard_layers::city::tiles3d::tileset::{Content, Inherited, read};
use isard_map::camera::volumes::StreamedVolumes;
use isard_map::camera::{Camera, View};
use std::fmt::Write as _;
use std::hint::black_box;

const B3DM: &[u8] = include_bytes!("../data/tiles3d/lille_L11_00.b3dm");
/// A point cloud quantized, its normals oct-encoded
const PNTS: &[u8] = include_bytes!("../data/tiles3d/pointCloudQuantizedOctEncoded.pnts");
/// Instances with a batch table, and a composite of two tiles
const I3DM: &[u8] = include_bytes!("../data/tiles3d/instancedWithBatchTable.i3dm");
const CMPT: &[u8] = include_bytes!("../data/tiles3d/composite.cmpt");

fn decoding(c: &mut Criterion) {
    let sog = sog_file::sog(64);
    let mut group = c.benchmark_group("decode");

    for (name, bytes) in [
        ("b3dm", B3DM),
        ("pnts", PNTS),
        ("i3dm", I3DM),
        ("cmpt", CMPT),
        ("sog", &sog),
    ] {
        assert!(
            decode(bytes, &DMat4::IDENTITY, true, &[], &[]).is_ok(),
            "{name} does not decode"
        );
        group.bench_function(name, |b| {
            b.iter(|| decode(black_box(bytes), &DMat4::IDENTITY, true, &[], &[]));
        });
    }
    group.finish();
}

/// A file of `data/tiles3d/tilesets`
fn tileset_file(path: &str) -> Vec<u8> {
    std::fs::read(format!("{}/data/tiles3d/tilesets/{path}", env!("CARGO_MANIFEST_DIR"))).expect("a tileset file")
}

fn tileset_reading(c: &mut Criterion) {
    let mut group = c.benchmark_group("tileset::read");

    for (name, url) in [
        (
            "batiments-3d",
            "https://prd-ign-mut-bat3.s3.sbg.io.cloud.ovh.net/tileset.json",
        ),
        (
            "lille",
            "https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json",
        ),
    ] {
        let json = tileset_file(&format!("{name}/tileset.json"));

        group.bench_function(name, |b| {
            b.iter(|| {
                let mut tiles = Vec::new();

                read(black_box(&json), url, &Inherited::ROOT, &mut tiles).expect("tileset");

                tiles
            });
        });
    }

    let base = "https://example.org/quadtree/";
    let json = tileset_file("sparse-implicit-quadtree/tileset.json");
    let subtrees: Vec<(String, Vec<u8>)> = std::fs::read_dir(format!(
        "{}/data/tiles3d/tilesets/sparse-implicit-quadtree/subtrees",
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
            let mut tiles = Vec::new();

            read(&json, &format!("{base}tileset.json"), &Inherited::ROOT, &mut tiles).expect("tileset");

            let mut next = 0;

            // Each placeholder whose subtree file is there, in the order the tiles grow
            while next < tiles.len() {
                let file = match tiles[next].contents.first() {
                    Some(Content::Tileset(url)) => subtrees.iter().find(|(u, _)| u == url),
                    _ => None,
                };

                if let Some((url, bytes)) = file
                    && let Some(placeholder) = tiles[next].implicit.take()
                    && let Some(tile) = placeholder.expand(bytes, url, &mut tiles).expect("subtree")
                {
                    tiles[next].children.push(tile);
                }
                next += 1;
            }

            tiles
        });
    });

    group.finish();
}

/// A quadtree tile over a region (radians) and its children down to `depth`, as JSON
fn region_tile(region: [f64; 4], error: f64, depth: u32, out: &mut String) {
    let [w, s, e, n] = region;

    let _ = write!(
        out,
        r#"{{"boundingVolume":{{"region":[{w},{s},{e},{n},0,120]}},"geometricError":{error},"content":{{"uri":"t.glb"}}"#
    );
    if depth > 0 {
        let (mx, my) = (f64::midpoint(w, e), f64::midpoint(s, n));
        let quarters = [[w, s, mx, my], [mx, s, e, my], [w, my, mx, n], [mx, my, e, n]];

        out.push_str(r#","children":["#);
        for (k, child) in quarters.into_iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            region_tile(child, error / 2.0, depth - 1, out);
        }
        out.push(']');
    }
    out.push('}');
}

/// The streaming of `source` brought to `view` as the 3D Tiles layer runs it, every tileset read and every content
/// loaded
fn settled(source: &Tiles3dSource, view: &View) -> Streaming<()> {
    let mut streaming = Streaming::new(glam::DVec3::ZERO, 16.0, usize::MAX);

    streaming.max_requests = usize::MAX;
    streaming.policy = Policy {
        ask_refined: true,
        siblings: SIBLINGS,
        ..Policy::default()
    };
    for _ in 0..64 {
        streaming.update(
            source,
            &StreamedVolumes::new(view, None, |key| source.volume(key)),
            (true, false),
            0.0,
        );

        let loads = streaming.take_work().load;

        if loads.is_empty() {
            break;
        }
        for load in loads {
            if streaming.tree().has(load.node, CHILDREN_IN_CONTENT) {
                let mut children = Vec::new();

                isard_graphic_engine::streaming::Source::children(source, load.key, &mut children);
                streaming.children_loaded(load.node, &*source, &children);
            } else {
                let _ = streaming.loaded(load.node, (), 1);
            }
        }
    }

    streaming
}

fn camera(lon: f64, lat: f64, zoom: f64, pitch: f64) -> View {
    let mut camera = Camera::new(lon, lat, zoom);

    camera.width = 1920.0;
    camera.height = 1080.0;
    camera.set_view(lon, lat, zoom, pitch, 0.0);
    camera.view()
}

fn traversal(c: &mut Criterion) {
    // 5,461 tiles (7 levels) over 40 km around Lille
    let (lon, lat) = (3.06f64.to_radians(), 50.63f64.to_radians());
    let half = 0.003;
    let mut root = String::new();

    region_tile([lon - half, lat - half, lon + half, lat + half], 256.0, 6, &mut root);

    let quadtree = format!(r#"{{"asset":{{"version":"1.1"}},"geometricError":512,"root":{root}}}"#);
    let lille = "https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json";
    let mut group = c.benchmark_group("tileset::select");

    for (name, (json, url), (zoom, pitch)) in [
        (
            "z13",
            (quadtree.as_bytes().to_vec(), "https://example.org/tileset.json"),
            (13.0, 0.0),
        ),
        (
            "z16 tilted",
            (quadtree.as_bytes().to_vec(), "https://example.org/tileset.json"),
            (16.0, 60.0),
        ),
        (
            "lille z16 tilted",
            (tileset_file("lille/tileset.json"), lille),
            (16.0, 60.0),
        ),
    ] {
        // Read whole: the tree's every tile known, as the former bench's
        let mut source = Tiles3dSource::new(url);

        source.read(ROOT, &json, url).expect("the tileset");

        let view = camera(3.06, 50.63, zoom, pitch);
        let mut streaming = settled(&source, &view);

        group.bench_function(name, |b| {
            b.iter(|| {
                streaming.update(
                    &source,
                    &StreamedVolumes::new(black_box(&view), None, |key| source.volume(key)),
                    (true, false),
                    0.0,
                )
            });
        });
    }

    group.finish();
}

criterion_group!(benches, decoding, tileset_reading, traversal);
criterion_main!(benches);
