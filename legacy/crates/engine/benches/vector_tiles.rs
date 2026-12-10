//! The vector tiles a view wants, the former selection (`select_lifted`, the previous view's tiles held, as
//! `vectorTilesInView` ran it) against the streaming's traversal over a tree kept from frame to frame
//! (`isard_engine::vector_tiles`), on views from above, pitched, over relief and on the globe, to levels 14 and 18:
//! a frame of a flight costs one of either. `cargo bench -p isard-engine --bench vector_tiles`

use criterion::{Criterion, criterion_group, criterion_main};
use isard_core::view::tiles::{Previous, select_lifted};
use isard_graphic_engine::streaming::Streaming;
use isard_layers::vector_tiles::source::{REFINE_PIXELS, VectorTileSource};
use isard_layers::xyz::source::key_tile;
use isard_map::camera::Camera;
use isard_map::camera::tiles::{ReliefTops, StreamedTiles, TileMeasure};
use isard_scene::cartography::vectors::KEPT_BYTES;
use std::collections::HashMap;
use std::hint::black_box;

fn camera(lon: f64, lat: f64, zoom: f64, pitch: f64) -> Camera {
    let mut c = Camera::new(lon, lat, zoom);

    c.width = 1280.0;
    c.height = 800.0;
    c.pitch = pitch;

    c
}

fn vector_tiles_in_view(c: &mut Criterion) {
    let mut group = c.benchmark_group("vector tiles in view");
    let mut globe = camera(10.0, 45.0, 3.0, 0.0);
    let mut alps = camera(6.8652, 45.8326, 12.5, 70.0);

    globe.globe = true;
    alps.elevation = 1500.0;

    let alps_tops = ReliefTops::new(
        (264..=268)
            .flat_map(|x| (179..=183).map(move |y| (isard_map::camera::tiles::TileId::new(9, x, y), 4800.0)))
            .collect::<HashMap<_, _>>(),
    );
    let flat = ReliefTops::default();
    let views = [
        ("paris z16", camera(2.3488, 48.8534, 16.0, 0.0), &flat),
        ("paris z16.8 62°", camera(2.3488, 48.8534, 16.8, 62.0), &flat),
        ("paris z15 70°", camera(2.3488, 48.8534, 15.0, 70.0), &flat),
        ("alps z12.5 70° relief", alps, &alps_tops),
        ("globe z3", globe, &flat),
    ];

    for deepest in [14, 18] {
        for (name, camera, tops) in &views {
            let view = camera.view();
            let previous: Vec<_> = select_lifted(
                &view,
                (0, deepest),
                REFINE_PIXELS,
                f64::INFINITY,
                (tops, &Previous::default()),
            )
            .into_iter()
            .map(|s| s.tile)
            .collect();

            group.bench_function(format!("former, {name}, to {deepest}"), |b| {
                b.iter(|| {
                    let mut held = Previous::default();

                    held.hold(previous.iter().copied());
                    select_lifted(
                        black_box(&view),
                        (0, deepest),
                        REFINE_PIXELS,
                        f64::INFINITY,
                        (tops, &held),
                    )
                });
            });

            let source = VectorTileSource {
                first_level: 0,
                deepest,
            };
            let mut streaming = Streaming::<()>::new(glam::DVec3::ZERO, 1.0, KEPT_BYTES);
            let measure = StreamedTiles {
                measure: TileMeasure::new(&view, tops, f64::INFINITY),
                key_tile,
                refine_pixels: REFINE_PIXELS,
                first_level: 0,
            };

            streaming.update(&source, &measure, (true, false), 0.0);
            group.bench_function(format!("streaming, {name}, to {deepest}"), |b| {
                b.iter(|| {
                    let measure = StreamedTiles {
                        measure: TileMeasure::new(black_box(&view), tops, f64::INFINITY),
                        key_tile,
                        refine_pixels: REFINE_PIXELS,
                        first_level: 0,
                    };

                    streaming.update(&source, &measure, (true, false), 0.0);
                    streaming.take_work()
                });
            });
        }
    }
    group.finish();
}

criterion_group!(benches, vector_tiles_in_view);
criterion_main!(benches);
