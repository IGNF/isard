//! The vector tiles a view wants, characterized (`tests/fixtures/vector-tiles-in-view.json`): recorded views (Paris
//! from above and pitched, the Alps pitched over relief, the globe, the antimeridian, a reach, a zoom back and forth
//! for the hysteresis) and the tiles the former selection chose for each (`select_lifted` with `2 × TILE_PX`, levels 0
//! to 18, as `vectorTilesInView` asked it for `vectors()`), the most wanted first. The streaming traversal that
//! replaced it is checked against the same file (`legacy/crates/engine/src/vector_tiles.rs`), and the tiles' measure
//! both use in `crates/domain/map/tests/vector_tiles_in_view.rs`.
//!
//! It stays here while the legacy selection does: the rasters and the relief still select through `select_lifted`
//! until their slices (12 onward) port it, and this file goes with it.
//!
//! `ISARD_RECORD=1 cargo test -p isard-core --test vector_tiles_in_view` writes the file again from the selection.

use isard_core::view::tiles::{Previous, select_lifted};
use isard_map::camera::Camera;
use isard_map::camera::tiles::ReliefTops;
use isard_map::camera::tiles::TileId;
use serde_json::{Value as Json, json};
use std::collections::HashMap;

/// The size a vector tile is refined past (CSS pixels): `2 × TILE_PX`, as `vectorTilesInView` gave it
const REFINE_PIXELS: f64 = 724.0;
/// The deepest level of `vectors()` (its overzoom level)
const DEEPEST: u8 = 18;

fn fixture_path() -> String {
    format!(
        "{}/../../../tests/fixtures/vector-tiles-in-view.json",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// The recorded views: name, camera (lon, lat, zoom, pitch, bearing, globe, elevation), the relief's tops (level, column,
/// row, metres), the reach, and whether the previous view's tiles are held (a sequence)
fn views() -> Vec<Json> {
    let paris = |zoom: f64, pitch: f64, bearing: f64| json!({ "lon": 2.3488, "lat": 48.8534, "zoom": zoom, "pitch": pitch, "bearing": bearing });
    // The Alps round Mont Blanc: the highest ground of the tiles of level 9 round it 4800 m
    let alps_tops: Vec<Json> = (264..=268)
        .flat_map(|x| (179..=183).map(move |y| json!([9, x, y, 4800.0])))
        .collect();

    vec![
        json!({ "name": "paris z16 from above", "camera": paris(16.0, 0.0, 0.0) }),
        json!({ "name": "paris z16.8 pitched 62 bearing -20", "camera": paris(16.8, 62.0, -20.0) }),
        json!({ "name": "paris z15 pitched 70 reach 3", "camera": paris(15.0, 70.0, 0.0), "reach": 3.0 }),
        json!({
            "name": "alps z12.5 pitched 70 over relief",
            "camera": { "lon": 6.8652, "lat": 45.8326, "zoom": 12.5, "pitch": 70.0, "bearing": 30.0, "elevation": 1500.0 },
            "tops": alps_tops,
        }),
        json!({ "name": "globe z3", "camera": { "lon": 10.0, "lat": 45.0, "zoom": 3.0, "globe": true } }),
        json!({ "name": "globe z5 pitched 50", "camera": { "lon": -60.0, "lat": 10.0, "zoom": 5.0, "pitch": 50.0, "globe": true } }),
        json!({
            "name": "antimeridian z6 pitched 40",
            "camera": { "lon": 179.9, "lat": -17.0, "zoom": 6.0, "pitch": 40.0, "bearing": 15.0 },
        }),
        // A zoom back and forth near where a level splits (14.5 from above): held split until 14.3
        json!({ "name": "zoom 14.6", "camera": paris(14.6, 0.0, 0.0) }),
        json!({ "name": "zoom 14.45 held", "camera": paris(14.45, 0.0, 0.0), "held": true }),
        json!({ "name": "zoom 14.35 held", "camera": paris(14.35, 0.0, 0.0), "held": true }),
        json!({ "name": "zoom 14.25 held", "camera": paris(14.25, 0.0, 0.0), "held": true }),
        json!({ "name": "zoom 14.45 fresh", "camera": paris(14.45, 0.0, 0.0) }),
    ]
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

/// The relief's tops of a recorded view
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

/// The tiles the former selection wants for each view, the previous one's held where the view says so
fn selected() -> Vec<Vec<[u32; 3]>> {
    let mut previous = Vec::new();

    views()
        .iter()
        .map(|view| {
            let mut held = Previous::default();

            if view["held"].as_bool() == Some(true) {
                held.hold(previous.iter().copied());
            }

            let reach = view["reach"].as_f64().unwrap_or(f64::INFINITY);
            let tiles: Vec<TileId> = select_lifted(
                &camera(view).view(),
                (0, DEEPEST),
                REFINE_PIXELS,
                reach,
                (&tops(view), &held),
            )
            .into_iter()
            .map(|s| s.tile)
            .collect();

            previous.clone_from(&tiles);

            tiles.iter().map(|t| [u32::from(t.z), t.x, t.y]).collect()
        })
        .collect()
}

#[test]
fn the_former_selection_wants_the_recorded_tiles() {
    let selected = selected();

    if std::env::var("ISARD_RECORD").is_ok() {
        let views: Vec<Json> = views()
            .into_iter()
            .zip(&selected)
            .map(|(mut view, tiles)| {
                view["tiles"] = json!(tiles);
                view
            })
            .collect();
        let fixture = json!({
            "about": "The vector tiles a view wants, the most wanted first: recorded from the former selection (legacy/crates/core/src/view/tiles.rs select_lifted, 724 CSS pixels, levels 0 to 18) by legacy/crates/core/tests/vector_tiles_in_view.rs; a 1280 × 800 camera; `held`: the previous view's tiles held (hysteresis)",
            "views": views,
        });
        let text = serde_json::to_string(&fixture).expect("JSON") + "\n";

        std::fs::write(fixture_path(), text).expect("the fixture written");
    }

    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(fixture_path()).expect("the fixture"))
        .expect("the fixture's JSON");

    for (view, tiles) in fixture["views"].as_array().expect("views").iter().zip(&selected) {
        let recorded: Vec<[u32; 3]> = serde_json::from_value(view["tiles"].clone()).expect("tiles");

        assert_eq!(&recorded, tiles, "{}", view["name"]);
    }
}
