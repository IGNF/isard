//! How a raster source loads and draws a sequence of views on the streaming traversal (`isard_layers::xyz::tiles::RasterTiles`
//! over `isard_graphic_engine::streaming`), against the former selection and cache recorded before slice 12.4
//! (`tests/fixtures/raster-tiles-streaming.json`): the requests of each frame, the tiles the ground draws and what each
//! draws (its own texture, the tile standing in, the fade), with arrivals, a tile not served (404), a tile that fails,
//! a source changed and a pool too small for a grazing view. The differences the traversal makes on purpose are
//! checked as such, each with its reason (`stated` in the file, and the comments here); the requests' urgency is not
//! compared: the traversal makes urgent the first `URGENT_REQUESTS` of the view's order and the coarse covers, the
//! former cache every tile in the foveal cone (both ask the screen center's first).
//!
//! The ground's tiles and samples are this crate's until slice 14, hence the test here rather than in
//! `crates/domain/layers/tests`.

use isard_graphic_engine::renderer::ground::{Clock, GroundSource, Look};
use isard_graphic_engine::streaming::Load;
use isard_layers::xyz::tiles::{Kind, RasterTiles};
use isard_map::camera::Camera;
use isard_map::camera::tiles::{ReliefTops, TileId};
use isard_rhi::memory::Numbers;
use serde_json::{Value as Json, json};
use std::collections::HashMap;

/// How long a tile fades in (ms), as the fixture was recorded
const FADE_MS: f64 = 200.0;

fn fixture() -> Json {
    let path = format!(
        "{}/../../../tests/fixtures/raster-tiles-streaming.json",
        env!("CARGO_MANIFEST_DIR")
    );

    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("its JSON")
}

/// The camera of a recorded frame, 1280 × 800 CSS pixels
fn camera(frame: &Json) -> Camera {
    let c = &frame["camera"];
    let number = |key: &str| c[key].as_f64().unwrap_or(0.0);
    let mut camera = Camera::new(number("lon"), number("lat"), number("zoom"));

    camera.width = 1280.0;
    camera.height = 800.0;
    camera.pitch = number("pitch");
    camera.bearing = number("bearing");

    camera
}

fn flat(tile: TileId) -> Json {
    json!([tile.z, tile.x, tile.y])
}

fn flat_tile((z, x, y): isard_graphic_engine::renderer::pages::Tile) -> Json {
    json!([z, x, y])
}

/// What the events of a recorded frame were: the first `arrive` requests answered, those at `missing` not served,
/// those at `failing` failed
struct Events {
    arrive: usize,
    missing: Vec<usize>,
    failing: Vec<usize>,
    stale: bool,
}

/// The events of the sequences, by frame name, as the former selection's characterization test played them, deleted in slice 27.0
fn events(name: &str) -> Events {
    let arrive = |arrive| Events {
        arrive,
        missing: Vec::new(),
        failing: Vec::new(),
        stale: false,
    };

    match name {
        "z12 all arrive"
        | "z15 first frame"
        | "z13 arrive"
        | "z16 pitched 80, 24 slots"
        | "z16 pitched 80, the pool full" => arrive(64),
        "z14 ancestors stand in" => arrive(3),
        "z13 some replaced" => arrive(2),
        "z14 one missing one failing" => Events {
            missing: vec![10],
            failing: vec![11],
            ..arrive(64)
        },
        "z13 stale, drawn until replaced" => Events {
            stale: true,
            ..arrive(0)
        },
        _ => arrive(0),
    }
}

/// A recorded sequence played on the streaming traversal, each frame as the fixture writes it
fn played(frames: &[Json]) -> Vec<Json> {
    let gpu = Numbers::default();
    let slots = frames[0]["slots"].as_u64().unwrap_or(256) as usize;
    let kind = Kind {
        zooms: (0, 19),
        slots,
        side: 256,
        elevation: false,
    };
    let look = Look {
        opacity: 1.0,
        saturation: 1.0,
        clip: [-1e9, 1e9],
    };
    let mut tiles = RasterTiles::new(&gpu, kind, look).expect("a pool");
    let tops = ReliefTops::default();
    // The requests in flight, in the order asked
    let mut pending: Vec<(Load, TileId)> = Vec::new();

    frames
        .iter()
        .zip(1u64..)
        .map(|(frame, number)| {
            let name = frame["name"].as_str().unwrap_or_default();
            let events = events(name);
            let now = frame["now"].as_f64().unwrap_or(0.0);

            if events.stale {
                tiles.invalidate();
            }
            tiles.update(&camera(frame).view(), &tops, (false, now));

            let (asked, cancelled) = tiles.take_requests();

            pending.retain(|(load, _)| !cancelled.contains(&load.node) && tiles.awaits(load.node));
            pending.extend(asked);

            let requests = pending.clone();

            for (place, &(load, _)) in requests.iter().enumerate().take(events.arrive) {
                if events.missing.contains(&place) {
                    tiles.missing(load.node);
                } else if events.failing.contains(&place) {
                    tiles.failed(load.node, now);
                } else {
                    tiles.install(load.node, None, now);
                }
            }
            pending.retain(|(load, _)| tiles.awaits(load.node));
            tiles.show_loaded();

            let by_slot: HashMap<u16, TileId> = tiles
                .pages()
                .pool
                .loaded()
                .map(|((z, x, y), slot)| (slot, TileId::new(z, x, y)))
                .collect();
            let clock = Clock {
                frame: number,
                now,
                fade_ms: FADE_MS,
            };
            let source = |part: Option<(u16, [f32; 4])>| part.and_then(|(slot, _)| by_slot.get(&slot).copied()).map(flat);
            let drawn: Vec<Json> = tiles
                .tiles()
                .to_vec()
                .into_iter()
                .map(|tile| {
                    let sample = tiles.sample(tile, clock);

                    json!({ "tile": flat_tile(tile), "front": source(sample.front), "back": source(sample.back), "fade": sample.fade })
                })
                .collect();

            json!({
                "name": name,
                "requests": requests.iter().map(|&(_, tile)| flat(tile)).collect::<Vec<_>>(),
                "urgent": requests.iter().map(|&(load, _)| load.urgent).collect::<Vec<_>>(),
                "drawn": drawn,
            })
        })
        .collect()
}

/// A drawn tile's sample as recorded, the fade rounded (f32 written as JSON)
fn sample_of(drawn: &Json) -> (Json, Json, Json, i64) {
    let fade = (drawn["fade"].as_f64().unwrap_or(1.0) * 1000.0).round() as i64;

    (
        drawn["tile"].clone(),
        drawn["front"].clone(),
        drawn["back"].clone(),
        fade,
    )
}

#[test]
fn the_streaming_traversal_loads_and_draws_the_recorded_sequences() {
    let fixture = fixture();

    for sequence in fixture["sequences"].as_array().expect("sequences") {
        let frames = sequence["frames"].as_array().expect("frames");

        for (recorded, frame) in frames.iter().zip(played(frames)) {
            let name = format!("{} / {}", sequence["name"], frame["name"]);

            // The same tiles asked, in the same order (the former plan listed those in flight again each frame: here
            // the requests in flight, in the order asked)
            assert_eq!(recorded["requests"], frame["requests"], "{name}: requests");

            let drawn: Vec<_> = frame["drawn"]
                .as_array()
                .expect("drawn")
                .iter()
                .map(sample_of)
                .collect();
            let expected: Vec<_> = recorded["drawn"]
                .as_array()
                .expect("drawn")
                .iter()
                .map(|d| {
                    let (tile, front, back, fade) = sample_of(d);

                    // Stated: a tile of a source changed replaces its former image at once, where the former cache
                    // faded it in over its ancestor (its old image, a coarser one, flickered between the two)
                    if name.contains("z13 some replaced") && fade == 0 {
                        (tile, front, Json::Null, 1000)
                    } else {
                        (tile, front, back, fade)
                    }
                })
                .collect();

            assert_eq!(drawn, expected, "{name}: drawn");
        }
    }
}

/// The tiles a source of levels `zooms` wants in a view, from its first level (those above have nothing to ask), sorted
fn wanted(camera: &Camera, zooms: (u8, u8), elevation: bool) -> Vec<TileId> {
    let gpu = Numbers::default();
    let kind = Kind {
        zooms,
        slots: 256,
        side: 256,
        elevation,
    };
    let look = Look {
        opacity: 1.0,
        saturation: 1.0,
        clip: [-1e9, 1e9],
    };
    let mut tiles = RasterTiles::new(&gpu, kind, look).expect("a pool");
    let tops = ReliefTops::default();
    let view = camera.view();

    tiles.update(&view, &tops, (false, 0.0));

    let mut streamed: Vec<TileId> = tiles.wanted().filter(|tile| tile.z >= zooms.0).collect();

    streamed.sort_unstable();

    streamed
}

#[test]
fn a_source_starting_past_level_zero_wants_the_tiles_the_former_selection_wanted() {
    use isard_geodesy::body::Body;

    let recorded: Json = serde_json::from_str(
        &std::fs::read_to_string(format!(
            "{}/../../../tests/fixtures/raster-tiles-from-a-level.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .expect("the fixture"),
    )
    .expect("its JSON");
    let mut cases = recorded["cases"].as_array().expect("cases").iter();

    // The visual tests' pitched views of the Moon and Mars (240 × 150 CSS pixels), a pitched globe of Mars, the
    // Earth pitched and zoomed out (no relief asked): the relief from level 3 there (6 on the Earth), the Moon's
    // mosaic in an equirectangular grid from Mercator level 1. Above its first level a tile measuring fine on screen
    // is not where the traversal stops: it goes down only where that level would show, as the former selection did
    // (else nothing is asked)
    let view = |body: Body, (lon, lat, zoom): (f64, f64, f64), (pitch, bearing): (f64, f64), size: (f64, f64)| {
        let mut camera = Camera::new(lon, lat, zoom);

        camera.body = body;
        camera.globe = true;
        camera.pitch = pitch;
        camera.bearing = bearing;
        (camera.width, camera.height) = size;

        camera
    };
    let views = [
        (
            "the Moon, Tycho",
            view(Body::MOON, (-11.4, -42.6, 7.4), (62.0, 180.0), (240.0, 150.0)),
        ),
        (
            "Mars, Olympus Mons",
            view(Body::MARS, (-133.6, 15.6, 6.3), (66.0, 0.0), (240.0, 150.0)),
        ),
        (
            "Mars, pitched globe",
            view(Body::MARS, (-133.5, 14.0, 6.0), (75.0, 0.0), (960.0, 600.0)),
        ),
        (
            "the Earth, pitched",
            view(Body::EARTH, (6.86, 45.83, 10.0), (70.0, 30.0), (1280.0, 800.0)),
        ),
        (
            "the Earth, zoomed out",
            view(Body::EARTH, (2.35, 48.85, 4.0), (40.0, 0.0), (1280.0, 800.0)),
        ),
    ];

    for (name, camera) in &views {
        let relief = if camera.body.is_earth() { 6 } else { 3 };

        for (zooms, elevation) in [((relief, 8), true), ((1, 9), false)] {
            let case = cases.next().expect("a recorded case");
            let former: Vec<TileId> = case["tiles"]
                .as_array()
                .expect("tiles")
                .iter()
                .map(|t| {
                    TileId::new(
                        t[0].as_u64().unwrap() as u8,
                        t[1].as_u64().unwrap() as u32,
                        t[2].as_u64().unwrap() as u32,
                    )
                })
                .collect();

            assert_eq!(case["name"], json!(format!("{name}, levels {zooms:?}")));
            assert_eq!(wanted(camera, zooms, elevation), former, "{name}, levels {zooms:?}");
        }
    }
}
