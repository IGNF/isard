//! The tiles of the ground drawn alone (`ground::tiles::GroundTiles`) against a recording of
//! isard's own answers, kept since,
//! `tests/fixtures/ground-tiles-in-view.json` (levels 0 to 20): the same tiles in the same order for every fresh view,
//! and over the sequences (a pan, a zoom across a level's threshold and back, the relief's tops arriving, the pitch
//! changing the tiles' error), each frame holding the levels of the one before.

mod common;

use common::{camera, tops};
use isard_map::ground::tiles::GroundTiles;
use serde_json::Value as Json;

fn fixture() -> Json {
    let path = format!(
        "{}/../../../tests/fixtures/ground-tiles-in-view.json",
        env!("CARGO_MANIFEST_DIR")
    );

    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON")
}

fn tiles(ground: &mut GroundTiles, frame: &Json) -> Vec<[u32; 3]> {
    ground
        .update(&camera(frame).view(), &tops(frame))
        .iter()
        .map(|&(z, x, y)| [u32::from(z), x, y])
        .collect()
}

fn expected(frame: &Json) -> Vec<[u32; 3]> {
    serde_json::from_value(frame["tiles"].clone()).expect("tiles")
}

#[test]
fn a_fresh_view_draws_the_ground_alone_over_the_recorded_tiles() {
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
fn over_a_sequence_the_ground_alone_holds_its_tiles_as_recorded() {
    for sequence in fixture()["sequences"].as_array().expect("sequences") {
        let mut ground = GroundTiles::default();

        for (k, frame) in sequence["frames"].as_array().expect("frames").iter().enumerate() {
            assert_eq!(tiles(&mut ground, frame), expected(frame), "{} #{k}", sequence["name"]);
        }
    }
}
