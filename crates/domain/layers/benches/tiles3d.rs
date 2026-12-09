//! Benchmarks of reading a 3D tile's content (`city::tiles3d::content`): a b3dm, a pnts, an i3dm, a cmpt (the
//! `CesiumGS` samples and a tile of the Lille photomesh) and a SOG file of 4,096 splats written here (the glTF and
//! meshopt decoding: `isard-graphic-engine`'s `benches/formats.rs`); and of reading a tileset (`city::tiles3d::tileset`):
//! the root of the IGN's Bâtiments 3D, the Lille photomesh, `CesiumGS`'s sparse implicit quadtree expanded from its
//! subtree files. `cargo bench -p isard-layers --features instanced,sog --bench tiles3d`. The JSON is read here with
//! serde's `float_roundtrip` (a dev-dependency of the crate), slower than the engines' reading.

#[path = "../tests/tiles3d/sog_file.rs"]
mod sog_file;

use criterion::{Criterion, criterion_group, criterion_main};
use glam::DMat4;
use isard_layers::city::tiles3d::content::decode;
use isard_layers::city::tiles3d::tileset::{Content, Inherited, read};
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

criterion_group!(benches, decoding, tileset_reading);
criterion_main!(benches);
