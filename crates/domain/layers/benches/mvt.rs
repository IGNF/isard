//! What reading a vector tile costs (`mvt::decode`), on the recorded tiles of the contract test: a city's tile (Paris,
//! OpenFreeMap and PLAN IGN), a mountain's (the Alps) and the world's at level 1. `cargo bench -p isard-layers`.

use criterion::{Criterion, criterion_group, criterion_main};
use isard_layers::vector_tiles::mvt;
use std::hint::black_box;
use std::io::Read as _;

fn tile(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../../tests/fixtures/mvt/{name}.pbf.gz",
        env!("CARGO_MANIFEST_DIR")
    );
    let raw = std::fs::read(path).expect("a recorded tile");
    let mut out = Vec::new();

    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut out)
        .expect("a gzipped tile");

    out
}

fn decoding(c: &mut Criterion) {
    let mut group = c.benchmark_group("mvt::decode");

    for name in [
        "paris-z14-openfreemap",
        "paris-z14-plan-ign",
        "alps-z12-openfreemap",
        "world-z1-openfreemap",
    ] {
        let bytes = tile(name);

        group.bench_function(name, |b| b.iter(|| mvt::decode(black_box(&bytes), |_| true)));
    }
    group.finish();
}

criterion_group!(benches, decoding);
criterion_main!(benches);
