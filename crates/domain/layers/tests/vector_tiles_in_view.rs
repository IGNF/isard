//! The vector tiles a view wants, against those recorded for a set of views (`tests/fixtures/vector-tiles-in-view.json`):
//! the streaming of `graphic-engine` over the vector tiles' tree asks for the same ones, in the same order.

use isard_graphic_engine::streaming::Streaming;
use isard_layers::vector_tiles::drawn::KEPT_BYTES;
use isard_layers::vector_tiles::source::{REFINE_PIXELS, VectorTileSource};
use isard_map::camera::Camera;
use isard_map::camera::tiles::{ReliefTops, StreamedTiles, TileId, TileMeasure, key_tile};
use serde_json::Value as Json;
use std::collections::HashMap;

/// The camera of a recorded view (as the recorded fixture states it)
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

/// A view `held` follows the one before in the same tree (its hysteresis), the others start a tree of their own
#[test]
fn the_traversal_wants_the_tiles_recorded() {
    let path = format!(
        "{}/../../../tests/fixtures/vector-tiles-in-view.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON");
    let source = VectorTileSource {
        first_level: 0,
        deepest: 18,
    };
    let mut streaming = Streaming::<()>::new(glam::DVec3::ZERO, 1.0, KEPT_BYTES);

    for view in fixture["views"].as_array().expect("views") {
        if view["held"].as_bool() != Some(true) {
            streaming = Streaming::<()>::new(glam::DVec3::ZERO, 1.0, KEPT_BYTES);
        }

        let tops = tops(view);
        let reach = view["reach"].as_f64().unwrap_or(f64::INFINITY);
        let frame = camera(view).view();

        streaming.update(
            &source,
            &StreamedTiles {
                measure: TileMeasure::new(&frame, &tops, reach),
                key_tile,
                refine_pixels: REFINE_PIXELS,
                first_level: 0,
            },
            (true, false),
            0.0,
        );

        let wanted: Vec<[u32; 3]> = streaming
            .wanted()
            .iter()
            .map(|&node| {
                let (z, x, y) = key_tile(streaming.tree().key(node));

                [u32::from(z), x, y]
            })
            .collect();
        let recorded: Vec<[u32; 3]> = serde_json::from_value(view["tiles"].clone()).expect("tiles");

        assert_eq!(wanted, recorded, "{}", view["name"]);
    }
}
