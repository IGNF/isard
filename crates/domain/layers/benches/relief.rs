//! What raising a relief tile's altitudes to the ellipsoid costs (`relief::altitudes::to_ellipsoid`: the geoid at each
//! of its pixels), in a grid, in one of the Antilles' with an island's over it, and far from all.
//! `cargo bench -p isard-layers --bench relief`.

use criterion::{Criterion, criterion_group, criterion_main};
use isard_layers::relief::altitudes::to_ellipsoid;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::SIDE;
use std::hint::black_box;

fn geoid_tiles(c: &mut Criterion) {
    let mut group = c.benchmark_group("relief::to_ellipsoid");
    let mut heights = vec![0.0_f32; SIDE * SIDE];

    for (name, tile) in [
        ("Paris z12", TileId::new(12, 2074, 1409)),
        ("Guadeloupe z9", TileId::new(9, 168, 232)),
        ("Atlantic z12", TileId::new(12, 1706, 1550)),
    ] {
        group.bench_function(name, |b| b.iter(|| to_ellipsoid(black_box(tile), &mut heights)));
    }
    group.finish();
}

criterion_group!(benches, geoid_tiles);
criterion_main!(benches);
