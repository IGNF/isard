//! What reading a vector tile costs (`mvt::decode`), on tiles recorded by the visual tests (the contract test's,
//! `tests/fixtures/mvt.json`): a city's tile (Paris, OpenFreeMap and PLAN IGN), a mountain's (the Alps) and the world's
//! at level 1. `cargo bench -p isard-layers`.

use criterion::{Criterion, criterion_group, criterion_main};
use isard_layers::vector_tiles::mvt;
use std::hint::black_box;
use std::io::Read as _;

/// The tiles: their name, their recording (the body gzipped) in `tests/visual/fixtures/`
const TILES: [(&str, &str); 4] = [
    ("paris-z14-openfreemap", "b2d19b54710781f19f62"),
    ("paris-z14-plan-ign", "89b67950a7878321de96"),
    ("alps-z12-openfreemap", "e6f9d25cca85d76cdef3"),
    ("world-z1-openfreemap", "1bd82b99cb537302d8b6"),
];

fn tile(recording: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../../tests/visual/fixtures/{recording}.gz",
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

    for (name, recording) in TILES {
        let bytes = tile(recording);

        group.bench_function(name, |b| b.iter(|| mvt::decode(black_box(&bytes), |_| true)));
    }
    group.finish();
}

criterion_group!(benches, decoding);
criterion_main!(benches);
