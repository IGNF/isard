//! The raster tiles a view wants and how a raster source loads them, characterized before slice 12 moves the rasters
//! onto the streaming traversal (`isard_graphic_engine::streaming`):
//!
//! - `tests/fixtures/raster-tiles-in-view.json`: the views of `vector-tiles-in-view.json` plus views over relief, and
//!   the tiles the former selection chose for each (`select_lifted` with `TILE_PX`, 362 CSS pixels, levels 0 to 19, as
//!   `RasterTiles::select` asks it), the most wanted first;
//! - `tests/fixtures/raster-tiles-streaming.json`: a sequence of frames played on the selection and `Cache::plan`, as
//!   `RasterTiles::want` and `plan_frame` do: the requests in order, the tiles drawn and what each draws (its own
//!   texture, an ancestor or nothing), with arrivals, a tile not served (404), a tile that fails, a source changed
//!   (`make_stale`) and a pool too small for a grazing view.
//!
//! They stay here while the legacy selection and cache do, then move with their test into the target crate.
//!
//! `ISARD_RECORD=1 cargo test -p isard-core --test raster_tiles` writes both files again from the former code.

use isard_core::raster::cache::{Cache, Motion, Plan};
use isard_core::view::tiles::{Previous, Selected, select_lifted};
use isard_map::camera::Camera;
use isard_map::camera::tiles::{ReliefTops, TileId};
use serde_json::{Value as Json, json};
use std::collections::HashMap;

/// The size a raster tile is refined past (CSS pixels): `TILE_PX` of `isard_scene::raster`
const REFINE_PIXELS: f64 = 362.0;
/// The levels of a raster source of the recorded views
const LEVELS: (u8, u8) = (0, 19);
/// How long a tile fades in (ms), as the ground samples it
const FADE_MS: f64 = 200.0;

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

/// What happens to a frame's requests: the first `arrive` of them arrive, `missing` are not served (404), `failing`
/// fail after their retries (both by their place among the requests); `stale`: the source changed before the frame (`setSource`)
#[derive(Default)]
struct Events {
    arrive: usize,
    missing: Vec<usize>,
    failing: Vec<usize>,
    stale: bool,
}

/// A frame of the sequence: the view, the pool's slots, the time (ms) and what happens to its requests
struct Step {
    name: &'static str,
    view: Json,
    slots: usize,
    now: f64,
    events: Events,
}

fn paris(zoom: f64, pitch: f64) -> Json {
    json!({ "camera": { "lon": 2.3488, "lat": 48.8534, "zoom": zoom, "pitch": pitch, "bearing": 0.0 } })
}

/// The sequences played: each starts from an empty pool
#[expect(
    clippy::too_many_lines,
    reason = "the recorded sequences: one list of data, read from top to bottom"
)]
fn sequences() -> Vec<(&'static str, Vec<Step>)> {
    let step = |name, view, now, events| Step {
        name,
        view,
        slots: 256,
        now,
        events,
    };
    vec![
        (
            "zoom in over paris, ancestors standing in",
            vec![
                step("z12 first frame", paris(12.0, 0.0), 0.0, Events::default()),
                step(
                    "z12 all arrive",
                    paris(12.0, 0.0),
                    16.0,
                    Events {
                        arrive: 64,
                        ..Events::default()
                    },
                ),
                step("z12 faded in", paris(12.0, 0.0), 400.0, Events::default()),
                step(
                    "z14 ancestors stand in",
                    paris(14.0, 0.0),
                    416.0,
                    Events {
                        arrive: 3,
                        ..Events::default()
                    },
                ),
                step("z14 half faded", paris(14.0, 0.0), 516.0, Events::default()),
            ],
        ),
        (
            "zoom out over paris, descendants standing in",
            vec![
                step(
                    "z15 first frame",
                    paris(15.0, 0.0),
                    0.0,
                    Events {
                        arrive: 64,
                        ..Events::default()
                    },
                ),
                step("z15 faded in", paris(15.0, 0.0), 400.0, Events::default()),
                step("z13 descendants stand in", paris(13.0, 0.0), 416.0, Events::default()),
            ],
        ),
        (
            "a tile not served, a tile failing",
            vec![
                step(
                    "z14 one missing one failing",
                    paris(14.0, 0.0),
                    0.0,
                    Events {
                        arrive: 64,
                        missing: vec![10],
                        failing: vec![11],
                        ..Events::default()
                    },
                ),
                step(
                    "z14 1.1 s after the failure",
                    paris(14.0, 0.0),
                    1100.0,
                    Events::default(),
                ),
                step("z14 past the backoff", paris(14.0, 0.0), 2100.0, Events::default()),
            ],
        ),
        (
            "a source changed",
            vec![
                step(
                    "z13 arrive",
                    paris(13.0, 0.0),
                    0.0,
                    Events {
                        arrive: 64,
                        ..Events::default()
                    },
                ),
                step(
                    "z13 stale, drawn until replaced",
                    paris(13.0, 0.0),
                    400.0,
                    Events {
                        stale: true,
                        ..Events::default()
                    },
                ),
                step(
                    "z13 some replaced",
                    paris(13.0, 0.0),
                    416.0,
                    Events {
                        arrive: 2,
                        ..Events::default()
                    },
                ),
            ],
        ),
        (
            "a pool too small for a grazing view",
            vec![
                Step {
                    name: "z16 pitched 80, 24 slots",
                    view: paris(16.0, 80.0),
                    slots: 24,
                    now: 0.0,
                    events: Events {
                        arrive: 64,
                        ..Events::default()
                    },
                },
                Step {
                    name: "z16 pitched 80, the pool full",
                    view: paris(16.0, 80.0),
                    slots: 24,
                    now: 16.0,
                    events: Events {
                        arrive: 64,
                        ..Events::default()
                    },
                },
            ],
        ),
    ]
}

/// What a tile drawn draws: its own texture and its fade, or the tile standing in for it (an ancestor or itself
/// coarser); null when nothing covers it
fn drawn(cache: &mut Cache, tile: TileId, frame: u64, now: f64) -> Json {
    let tiles_by_slot: HashMap<u16, TileId> = cache.loaded().map(|(tile, slot)| (slot, tile)).collect();
    let (sample, _) = cache.sample(tile, frame, now, FADE_MS);
    let source = |part: Option<(u16, [f32; 4])>| part.and_then(|(slot, _)| tiles_by_slot.get(&slot).copied()).map(flat);

    json!({ "tile": flat(tile), "front": source(sample.front), "back": source(sample.back), "fade": sample.fade })
}

/// A sequence played frame by frame, each frame's requests, tiles drawn and backoffs recorded
fn played(steps: &[Step]) -> Vec<Json> {
    let mut cache = Cache::new(LEVELS.0, LEVELS.1, steps[0].slots);
    let mut plan = Plan::default();
    let mut previous = Previous::default();

    steps
        .iter()
        .zip(1u64..)
        .map(|(step, frame)| {
            if step.events.stale {
                cache.make_stale();
            }

            let wanted = selected(&step.view, &previous);

            previous.hold(wanted.iter().map(|s| s.tile));
            cache.plan(&mut plan, &wanted, &[], frame, step.now, Motion::default());

            let requests: Vec<Json> = plan.missing.iter().copied().map(flat).collect();
            let urgent = plan.urgent.clone();
            let mut backoffs = Vec::new();

            for (place, &tile) in plan.missing.clone().iter().enumerate().take(step.events.arrive) {
                if step.events.missing.contains(&place) {
                    cache.missing(tile);
                } else if step.events.failing.contains(&place) {
                    backoffs.push(json!({ "tile": flat(tile), "ms": cache.failed(tile, step.now) }));
                } else {
                    cache.succeeded(tile);
                    cache.install(tile, None, frame, step.now);
                }
            }

            let tiles: Vec<Json> = plan
                .tiles
                .clone()
                .into_iter()
                .map(|tile| drawn(&mut cache, tile, frame, step.now))
                .collect();

            json!({
                "name": step.name,
                "camera": step.view["camera"],
                "slots": step.slots,
                "now": step.now,
                "requests": requests,
                "urgent": urgent,
                "deferred": plan.deferred,
                "backoffs": backoffs,
                "drawn": tiles,
            })
        })
        .collect()
}

#[test]
fn the_former_cache_loads_and_draws_the_recorded_sequences() {
    let sequences: Vec<Json> = sequences()
        .iter()
        .map(|(name, steps)| json!({ "name": name, "frames": played(steps) }))
        .collect();
    let fixture = recorded(
        "raster-tiles-streaming.json",
        &json!({
            "about": "How a raster source loads and draws a sequence of views: recorded from the former selection and cache (select_lifted at 362 CSS pixels, levels 0 to 19, then Cache::plan, as RasterTiles::want and plan_frame do) by legacy/crates/core/tests/raster_tiles.rs; each sequence from an empty pool; per frame the requests in order (and whether urgent), the backoff of a tile that failed (ms), and per tile drawn its own texture (`front`), the tile standing in (`back`) and the fade; a tile 'arrives' when installed before the tiles are drawn",
            "stated": {
                "backoff": "the streaming traversal waits 1 s before asking a failed tile again (graphic-engine streaming RETRY_FIRST_MS), doubled up to 30 s; the former cache waits the same 1 s (its own 2 s gone), so the backoffs recorded here are the streaming traversal's",
                "cancel": "a request no longer needed is cancelled after 250 ms (streaming CANCEL_AFTER_MS); the former engine let it run 300 ms (STALE_GRACE_MS)",
                "cover": "the coarse tiles first (COVER_LEVELS) only where the traversal does not already keep an ancestor"
            },
            "refinePixels": REFINE_PIXELS,
            "levels": [LEVELS.0, LEVELS.1],
            "fadeMs": FADE_MS,
            "sequences": sequences,
        }),
    );

    for (recorded, sequence) in fixture["sequences"]
        .as_array()
        .expect("sequences")
        .iter()
        .zip(&sequences)
    {
        for (recorded, frame) in recorded["frames"]
            .as_array()
            .expect("frames")
            .iter()
            .zip(sequence["frames"].as_array().expect("frames"))
        {
            assert_eq!(recorded, frame, "{} / {}", sequence["name"], frame["name"]);
        }
    }
}
