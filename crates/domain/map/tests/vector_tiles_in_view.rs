//! The tiles' measure (`isard_map::camera::tiles::TileMeasure`) against the recorded views of
//! `tests/fixtures/vector-tiles-in-view.json` (724 CSS pixels) and `raster-tiles-in-view.json` (362, the rasters'): each tile the former selection wanted is in view, its parent was big
//! enough on screen to be refined, and it was not (or stands at the deepest level). The views that hold the previous
//! one's tiles (`held`, the hysteresis) are left out: their tiles follow the view before, not the measure alone.
//!
//! The files were recorded from the former selection, deleted in slice 27.0: they are now frozen references. The
//! streaming traversal that replaced it is tested against them in `crates/domain/layers/src/vector_tiles/loading.rs`.

use isard_map::camera::Camera;
use isard_map::camera::tiles::{GLOBE_MIN_Z, ReliefTops, TileId, TileMeasure};
use serde_json::Value as Json;
use std::collections::HashMap;

/// The size a vector tile is refined past (CSS pixels), as `vector-tiles-in-view.json` was recorded with (the raster
/// fixture says its own, `refinePixels`)
const VECTOR_REFINE_PIXELS: f64 = 724.0;
/// The deepest level `vector-tiles-in-view.json` was recorded with (the raster fixture says its own, `levels`)
const VECTOR_DEEPEST: u8 = 18;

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

/// Checks every view of the fixture `name` against the measure
fn check_fixture(name: &str) {
    let path = format!("{}/../../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON");
    let refine_pixels = fixture["refinePixels"].as_f64().unwrap_or(VECTOR_REFINE_PIXELS);
    let deepest = fixture["levels"][1].as_u64().map_or(VECTOR_DEEPEST, |z| z as u8);

    for view in fixture["views"].as_array().expect("views") {
        if view["held"].as_bool() == Some(true) {
            continue;
        }

        let name = &view["name"];
        let frame = camera(view).view();
        let tops = tops(view);
        let measure = TileMeasure::new(&frame, &tops, view["reach"].as_f64().unwrap_or(f64::INFINITY));
        let always_split = |tile: TileId| measure.on_globe() && tile.z < GLOBE_MIN_Z;
        let tiles: Vec<TileId> = serde_json::from_value::<Vec<[u32; 3]>>(view["tiles"].clone())
            .expect("tiles")
            .into_iter()
            .map(|[z, x, y]| TileId::new(z as u8, x, y))
            .collect();

        assert!(!tiles.is_empty(), "{name}");
        for tile in tiles {
            let seen = measure
                .measure(tile)
                .unwrap_or_else(|| panic!("{name}: {tile:?} in view"));

            assert!(
                tile.z == deepest || always_split(tile) || seen.size <= refine_pixels,
                "{name}: {tile:?} small enough to be kept ({} px)",
                seen.size
            );
            if let Some(parent) = tile.parent() {
                let parent_size = measure.measure(parent).map_or(0.0, |s| s.size);

                assert!(
                    always_split(parent) || parent_size > refine_pixels,
                    "{name}: {parent:?} big enough to be refined ({parent_size} px)"
                );
            }
        }
    }
}

#[test]
fn the_measure_sees_and_sizes_the_recorded_vector_tiles_as_the_former_selection_did() {
    check_fixture("vector-tiles-in-view.json");
}

#[test]
fn the_measure_sees_and_sizes_the_recorded_raster_tiles_as_the_former_selection_did() {
    check_fixture("raster-tiles-in-view.json");
}
