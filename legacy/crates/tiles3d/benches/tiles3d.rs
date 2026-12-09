//! Benchmarks of the hot paths of `isard-tiles3d`: decoding a b3dm, pnts, i3dm and cmpt tile (`--features instanced` for the last two), the selection of a large tileset tree (the
//! glTF and meshopt decoding: `isard-graphic-engine`'s `benches/formats.rs`). `cargo bench -p isard-tiles3d`

use criterion::{Criterion, criterion_group, criterion_main};
use glam::DMat4;
use isard_core::loading::Readiness;
use isard_map::camera::Camera;
use isard_tiles3d::decode;
use isard_tiles3d::tileset::{self, Tree};
use std::fmt::Write;
use std::hint::black_box;

const B3DM: &[u8] = include_bytes!("../data/lille_L11_00.b3dm");
/// A point cloud quantized, its normals oct-encoded (the `CesiumGS` sample)
const PNTS: &[u8] = include_bytes!("../data/pointCloudQuantizedOctEncoded.pnts");
/// Instances with a batch table, and a composite of two tiles (the `CesiumGS` samples; feature `instanced`)
#[cfg(feature = "instanced")]
const I3DM: &[u8] = include_bytes!("../data/instancedWithBatchTable.i3dm");
#[cfg(feature = "instanced")]
const CMPT: &[u8] = include_bytes!("../data/composite.cmpt");

fn decoding(c: &mut Criterion) {
    let mut group = c.benchmark_group("decode");

    group.bench_function("b3dm", |b| {
        b.iter(|| decode::decode(black_box(B3DM), &DMat4::IDENTITY, true, &[], &[]));
    });
    group.bench_function("pnts", |b| {
        b.iter(|| decode::decode(black_box(PNTS), &DMat4::IDENTITY, true, &[], &[]));
    });
    #[cfg(feature = "instanced")]
    group.bench_function("i3dm", |b| {
        b.iter(|| decode::decode(black_box(I3DM), &DMat4::IDENTITY, true, &[], &[]));
    });
    #[cfg(feature = "instanced")]
    group.bench_function("cmpt", |b| {
        b.iter(|| decode::decode(black_box(CMPT), &DMat4::IDENTITY, true, &[], &[]));
    });
    group.finish();
}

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

criterion_group!(benches, decoding, tree_selection);
criterion_main!(benches);
