//! The raster tiles a view wants, characterized before slice 12 moved the rasters onto the streaming traversal
//! (`isard_graphic_engine::streaming`): `tests/fixtures/raster-tiles-in-view.json`, the views of
//! `vector-tiles-in-view.json` plus views over relief, and the tiles the former selection chose for each
//! (`select_lifted` with `TILE_PX`, 362 CSS pixels, levels 0 to 19), the most wanted first. The selection stays for the
//! ground drawn alone (slice 14); the rasters' traversal is checked against the file in
//! `crates/domain/layers/tests/raster_tiles_streaming.rs`, with `raster-tiles-streaming.json`, recorded here from the
//! former cache before slice 12.4 removed it.
//!
//! `ISARD_RECORD=1 cargo test -p isard-core --test raster_tiles` writes the file again from the former selection.

use isard_core::view::tiles::{Previous, Selected, select_lifted};
use isard_map::camera::Camera;
use isard_map::camera::tiles::{ReliefTops, TileId};
use serde_json::{Value as Json, json};
use std::collections::HashMap;

/// The size a raster tile is refined past (CSS pixels): `TILE_PX` of `isard_scene::raster`
const REFINE_PIXELS: f64 = 362.0;
/// The levels of a raster source of the recorded views
const LEVELS: (u8, u8) = (0, 19);

fn fixture_path(name: &str) -> String {
    format!("{}/../../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// Writes `fixture` to `name` when recording, then reads the file back
fn recorded(name: &str, fixture: &Json) -> Json {
    if std::env::var("ISARD_RECORD").is_ok() {
        let text = serde_json::to_string(fixture).expect("JSON") + "\n";

        std::fs::write(fixture_path(name), text).expect("the fixture written");
    }

    serde_json::from_str(&std::fs::read_to_string(fixture_path(name)).expect("the fixture")).expect("its JSON")
}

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

/// The tiles of a raster source in a view, held to the previous view's where `previous` is given
fn selected(view: &Json, previous: &Previous) -> Vec<Selected> {
    select_lifted(
        &camera(view).view(),
        LEVELS,
        REFINE_PIXELS,
        f64::INFINITY,
        (&tops(view), previous),
    )
}

fn flat(tile: TileId) -> Json {
    json!([tile.z, tile.x, tile.y])
}

/// The views of the vector tiles' fixture (their cameras, tops and holds), plus views over relief
fn views() -> Vec<Json> {
    let vector: Json =
        serde_json::from_str(&std::fs::read_to_string(fixture_path("vector-tiles-in-view.json")).expect("fixture"))
            .expect("its JSON");
    // The Pyrenees round the Vignemale, the highest ground of the tiles of level 10 round it 3000 m
    let pyrenees_tops: Vec<Json> = (512..=516)
        .flat_map(|x| (745..=749).map(move |y| json!([10, x, y, 3000.0])))
        .collect();
    // Reunion island's Piton des Neiges, 3000 m in the tiles of level 11 round it
    let reunion_tops: Vec<Json> = (1330..=1333)
        .flat_map(|x| (1149..=1152).map(move |y| json!([11, x, y, 3000.0])))
        .collect();
    let mut views: Vec<Json> = vector["views"]
        .as_array()
        .expect("views")
        .iter()
        .filter(|view| view["reach"].is_null())
        .map(|view| {
            let mut view = view.clone();

            view.as_object_mut().expect("a view").remove("tiles");
            view
        })
        .collect();

    views.push(json!({
        "name": "pyrenees z13 pitched 75 over relief",
        "camera": { "lon": -0.1475, "lat": 42.7742, "zoom": 13.0, "pitch": 75.0, "bearing": 170.0, "elevation": 2000.0 },
        "tops": pyrenees_tops,
    }));
    views.push(json!({
        "name": "reunion z11 pitched 60 over relief",
        "camera": { "lon": 55.4781, "lat": -21.0989, "zoom": 11.0, "pitch": 60.0, "bearing": -40.0, "elevation": 1200.0 },
        "tops": reunion_tops,
    }));

    views
}

#[test]
fn the_former_selection_wants_the_recorded_raster_tiles() {
    let mut previous_tiles = Vec::new();
    let views: Vec<Json> = views()
        .into_iter()
        .map(|mut view| {
            let mut held = Previous::default();

            if view["held"].as_bool() == Some(true) {
                held.hold(previous_tiles.iter().copied());
            }

            let tiles: Vec<TileId> = selected(&view, &held).into_iter().map(|s| s.tile).collect();

            view["tiles"] = tiles.iter().copied().map(flat).collect();
            previous_tiles = tiles;
            view
        })
        .collect();
    let fixture = recorded(
        "raster-tiles-in-view.json",
        &json!({
            "about": "The raster tiles a view wants, the most wanted first: recorded from the former selection (legacy/crates/core/src/view/tiles.rs select_lifted, 362 CSS pixels, levels 0 to 19, as RasterTiles::select asks it) by legacy/crates/core/tests/raster_tiles.rs; a 1280 × 800 camera; `held`: the previous view's tiles held (hysteresis)",
            "refinePixels": REFINE_PIXELS,
            "levels": [LEVELS.0, LEVELS.1],
            "views": views,
        }),
    );

    for (recorded, view) in fixture["views"].as_array().expect("views").iter().zip(&views) {
        assert_eq!(recorded["tiles"], view["tiles"], "{}", view["name"]);
    }
}
