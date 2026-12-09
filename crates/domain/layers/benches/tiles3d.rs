//! Benchmarks of reading a 3D tile's content (`city::tiles3d::content`): a b3dm, a pnts, an i3dm, a cmpt (the
//! `CesiumGS` samples and a tile of the Lille photomesh) and a SOG file of 4,096 splats written here (the glTF and
//! meshopt decoding: `isard-graphic-engine`'s `benches/formats.rs`). `cargo bench -p isard-layers --features
//! instanced,sog --bench tiles3d`

#[path = "../tests/tiles3d/sog_file.rs"]
mod sog_file;

use criterion::{Criterion, criterion_group, criterion_main};
use glam::DMat4;
use isard_layers::city::tiles3d::content::decode;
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

criterion_group!(benches, decoding);
criterion_main!(benches);
