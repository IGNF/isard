//! The tiles of the ground drawn alone on the streaming traversal (`ground::tiles::GroundTiles`), against the former
//! selection's, recorded in `tests/fixtures/ground-tiles-in-view.json` (recorded from the former selection, deleted in slice 27.0, levels 0 to 20, the previous
//! frame's tiles held): the same tiles in the same order for every fresh view, and over the sequences (a pan, a zoom
//! across a level's threshold and back, the relief's tops arriving, the pitch changing the tiles' error), each frame
//! holding the one before: the streaming's hysteresis on the nodes split by its last traversal holds the levels the
//! former selection's previous tiles held.

use isard_map::camera::Camera;
use isard_map::camera::tiles::{ReliefTops, TileId};
use isard_map::ground::tiles::GroundTiles;
use serde_json::Value as Json;
use std::collections::HashMap;

/// The camera of a recorded view, 1280 × 800 CSS pixels
fn camera(c: &Json) -> Camera {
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
fn tops(tops: &Json) -> ReliefTops {
    let tops: HashMap<TileId, f32> = tops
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

fn fixture() -> Json {
    let path = format!(
        "{}/../../../tests/fixtures/ground-tiles-in-view.json",
        env!("CARGO_MANIFEST_DIR")
    );

    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON")
}

fn tiles(ground: &mut GroundTiles, frame: &Json) -> Vec<[u32; 3]> {
    ground
        .update(&camera(&frame["camera"]).view(), &tops(&frame["tops"]))
        .iter()
        .map(|&(z, x, y)| [u32::from(z), x, y])
        .collect()
}

fn expected(frame: &Json) -> Vec<[u32; 3]> {
    serde_json::from_value(frame["tiles"].clone()).expect("tiles")
}

#[test]
fn a_fresh_view_draws_the_ground_alone_over_the_tiles_the_former_selection_chose() {
    for view in fixture()["views"].as_array().expect("views") {
        assert_eq!(
            tiles(&mut GroundTiles::default(), view),
            expected(view),
            "{}",
            view["name"]
        );
    }
}

#[test]
fn over_a_sequence_the_ground_alone_holds_its_tiles_as_the_former_selection_did() {
    for sequence in fixture()["sequences"].as_array().expect("sequences") {
        let mut ground = GroundTiles::default();

        for (k, frame) in sequence["frames"].as_array().expect("frames").iter().enumerate() {
            assert_eq!(tiles(&mut ground, frame), expected(frame), "{} #{k}", sequence["name"]);
        }
    }
}
