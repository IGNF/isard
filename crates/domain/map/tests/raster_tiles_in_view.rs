//! The raster tiles a view wants on the streaming traversal (`isard_graphic_engine::streaming` over
//! `ground::pyramid::XyzSource`, measured by `isard_map::camera::tiles::StreamedTiles` at 362 CSS pixels), against the
//! former selection's, recorded in `tests/fixtures/raster-tiles-in-view.json` (recorded from the former selection, deleted in slice 27.0, levels 0 to 19): the same
//! tiles, in the same order, for every view that does not hold the previous one's (`held`: the hysteresis follows the
//! view before, not the measure alone).

use isard_graphic_engine::streaming::Streaming;
use isard_map::camera::Camera;
use isard_map::camera::tiles::key_tile;
use isard_map::camera::tiles::{ReliefTops, StreamedTiles, TileId, TileMeasure};
use isard_map::ground::pyramid::{RASTER_PIXELS, XyzSource};
use serde_json::Value as Json;
use std::collections::HashMap;

/// The camera of a recorded view, 1280 × 800 CSS pixels
fn camera(view: &Json) -> Camera {
    let c = &view["camera"];
    let number = |key: &str| c[key].as_f64().unwrap_or(0.0);
    let mut camera = Camera::new(number("lon"), number("lat"), number("zoom"));

    camera.width = 1280.0;
    camera.height = 800.0;
    camera.pitch = number("pitch");
    camera.bearing = number("bearing");
    camera.globe = c["globe"].as_bool().unwrap_or(false);
    camera.elevation = number("elevation");

    camera
}

/// The relief's tops of a recorded view (level, column, row, metres)
fn tops(view: &Json) -> ReliefTops {
    let tops: HashMap<TileId, f32> = view["tops"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            let n = |i: usize| t[i].as_f64().unwrap_or(0.0);

            (TileId::new(n(0) as u8, n(1) as u32, n(2) as u32), n(3) as f32)
        })
        .collect();

    ReliefTops::new(tops)
}

#[test]
fn the_traversal_wants_the_raster_tiles_the_former_selection_wanted() {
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

        streaming.update(&source, &measure, (true, false), 0.0);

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
