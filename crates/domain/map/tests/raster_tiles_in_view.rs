//! The raster tiles a view wants on the streaming traversal (`isard_graphic_engine::streaming` over
//! `ground::pyramid::XyzSource`, measured by `isard_map::camera::tiles::StreamedTiles` at 362 CSS pixels) against a
//! recording of isard's own answers, kept since, `tests/fixtures/raster-tiles-in-view.json` (levels 0 to 19): the same tiles, in the same order,
//! for every view that does not hold the previous one's (`held`: the hysteresis follows the view before, not the
//! measure alone).

mod common;

use common::{camera, tops};
use isard_graphic_engine::streaming::{Motion, Streaming};
use isard_map::camera::tiles::{StreamedTiles, TileMeasure, key_tile};
use isard_map::ground::pyramid::{RASTER_PIXELS, XyzSource};
use serde_json::Value as Json;

#[test]
fn the_traversal_wants_the_recorded_raster_tiles() {
    let path = format!(
        "{}/../../../tests/fixtures/raster-tiles-in-view.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON");
    let source = XyzSource {
        first_level: 0,
        deepest: 19,
        refine_pixels: RASTER_PIXELS,
    };

    for view in fixture["views"].as_array().expect("views") {
        if view["held"].as_bool() == Some(true) {
            continue;
        }

        let frame = camera(view).view();
        let tops = tops(view);
        let measure = StreamedTiles {
            measure: TileMeasure::new(&frame, &tops, f64::INFINITY),
            key_tile,
            refine_pixels: RASTER_PIXELS,
            first_level: source.first_level,
        };
        let mut streaming = Streaming::<()>::new(glam::DVec3::ZERO, 1.0, usize::MAX);

        streaming.update(&source, &measure, Motion::ARRIVED, 0.0);

        let wanted: Vec<[u32; 3]> = streaming
            .wanted()
            .iter()
            .map(|&node| {
                let (z, x, y) = key_tile(streaming.tree().key(node));

                [u32::from(z), x, y]
            })
            .collect();
        let expected: Vec<[u32; 3]> = serde_json::from_value(view["tiles"].clone()).expect("tiles");

        assert_eq!(wanted, expected, "{}", view["name"]);
    }
}
