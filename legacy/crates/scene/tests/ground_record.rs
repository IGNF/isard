//! Records, on the ground of `isard_scene::ground` before slice 14.3, the characterizations the new ground is read
//! against: `tests/fixtures/ground-tiles-in-view.json` (the tiles of the relief's ground drawn alone, `select`, fresh
//! for the views of `raster-tiles-in-view.json` and over sequences of views each holding the one before: a pan, a
//! zoom across a level's threshold, the relief's tops arriving) and `tests/fixtures/ground-draws.json` (the draws,
//! instances, uniforms, lists and runs `Ground::{draw_ground, draw, draw_around}` record). Run once with
//! `RECORD_GROUND=1`; removed with the old ground.

use isard_core::view::tiles::Previous;
use isard_graphic_engine::renderer::pages::Sample;
use isard_map::camera::Camera;
use isard_map::camera::tiles::{ReliefTops, TileId};
use isard_rhi::memory::{Image, Object, Released};
use isard_scene::ground::{Clock, Ground, GroundSource, Look};
use serde_json::{Value as Json, json};
use std::collections::HashMap;

fn root() -> String {
    format!("{}/../../..", env!("CARGO_MANIFEST_DIR"))
}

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

fn tops_of(tops: &Json) -> ReliefTops {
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

fn tiles_json(tiles: &[TileId]) -> Json {
    json!(tiles.iter().map(|t| [u32::from(t.z), t.x, t.y]).collect::<Vec<_>>())
}

/// A sequence of views, each holding the tiles of the one before
fn sequence(name: &str, frames: &[(Json, Json)]) -> Json {
    let mut previous = Previous::default();
    let frames: Vec<Json> = frames
        .iter()
        .map(|(c, tops)| {
            let view = camera(c).view();
            let tiles: Vec<TileId> = isard_scene::ground::select(&view, &tops_of(tops), &previous)
                .into_iter()
                .map(|s| s.tile)
                .collect();

            previous.hold(tiles.iter().copied());
            json!({ "camera": c, "tops": tops, "tiles": tiles_json(&tiles) })
        })
        .collect();

    json!({ "name": name, "frames": frames })
}

fn record_tiles(raster: &Json) -> Json {
    let fresh: Vec<Json> = raster["views"]
        .as_array()
        .expect("views")
        .iter()
        .filter(|v| v["held"].as_bool() != Some(true))
        .map(|v| {
            let view = camera(&v["camera"]).view();
            let tiles: Vec<TileId> = isard_scene::ground::select(&view, &tops_of(&v["tops"]), &Previous::default())
                .into_iter()
                .map(|s| s.tile)
                .collect();

            json!({ "name": v["name"], "camera": v["camera"], "tops": v["tops"], "tiles": tiles_json(&tiles) })
        })
        .collect();
    let views = raster["views"].as_array().expect("views");
    let alps = views
        .iter()
        .find(|v| v["name"].as_str().is_some_and(|n| n.starts_with("alps")))
        .expect("alps");
    let pan = |lon0: f64, lat: f64, zoom: f64, pitch: f64, step: f64| -> Vec<(Json, Json)> {
        (0..10)
            .map(|k| {
                (
                    json!({ "lon": lon0 + step * f64::from(k), "lat": lat, "zoom": zoom, "pitch": pitch, "bearing": 0.0 }),
                    json!([]),
                )
            })
            .collect()
    };
    let zoom: Vec<(Json, Json)> = [
        14.6, 14.5, 14.45, 14.4, 14.35, 14.3, 14.25, 14.2, 14.3, 14.45, 14.6, 14.7,
    ]
    .iter()
    .map(|&z| {
        (
            json!({ "lon": 2.3488, "lat": 48.8534, "zoom": z, "pitch": 0.0, "bearing": 0.0 }),
            json!([]),
        )
    })
    .collect();
    let alps_at = |k: u32| {
        let mut c = alps["camera"].clone();

        c["lon"] = json!(6.8652 + 0.01 * f64::from(k));
        c
    };
    let tops_arriving: Vec<(Json, Json)> = [(0, json!([])), (0, json!([])), (0, alps["tops"].clone())]
        .into_iter()
        .chain((0..4).map(|k| (k, alps["tops"].clone())))
        .map(|(k, tops)| (alps_at(k), tops))
        .collect();
    let pitch: Vec<(Json, Json)> = [0.0, 20.0, 40.0, 55.0, 65.0, 72.0, 65.0, 50.0]
        .iter()
        .map(|&p| {
            (
                json!({ "lon": 2.3488, "lat": 48.8534, "zoom": 15.2, "pitch": p, "bearing": 10.0 }),
                json!([]),
            )
        })
        .collect();
    let sequences = vec![
        sequence(
            "pan east, Paris z14.4 from above",
            &pan(2.3488, 48.8534, 14.4, 0.0, 0.004),
        ),
        sequence("pan north-east, pitched 60 z13.3", &pan(2.30, 48.80, 13.3, 60.0, 0.01)),
        sequence("zoom out then in across level 14's threshold, Paris", &zoom),
        sequence(
            "the relief's tops arriving, then a pan, Alps pitched 70",
            &tops_arriving,
        ),
        sequence("the error changing with the pitch, Paris z15.2", &pitch),
    ];

    json!({
        "about": "The tiles of the relief's ground drawn alone (no raster layer), the most wanted first: recorded from the \
                  former selection (isard_scene::ground::select: core::view::tiles::select_lifted at 362 CSS pixels, \
                  levels 0 to 20, the previous frame's tiles held) by legacy/crates/scene/tests/ground_record.rs before \
                  slice 14.3; a 1280 x 800 camera. `views`: fresh, the views of raster-tiles-in-view.json; `sequences`: \
                  each frame holding the tiles of the one before (a pan, a zoom across a threshold, the relief's tops \
                  arriving, the pitch changing)",
        "levels": [0, 20],
        "refinePixels": 362.0,
        "views": fresh,
        "sequences": sequences,
    })
}

/// A source of the fixture: its pool's id, deepest level, tiles, look; what it has on a tile and where the relief's
/// altitudes of a tile are, both computed from the tile alone
struct Source {
    pool: Image,
    max_z: u8,
    tiles: Vec<TileId>,
    look: Look,
}

impl GroundSource for Source {
    fn pool(&self) -> &Image {
        &self.pool
    }

    fn max_z(&self) -> u8 {
        self.max_z
    }

    fn tiles(&self) -> &[TileId] {
        &self.tiles
    }

    fn look(&self) -> Look {
        self.look
    }

    fn sample(&mut self, tile: TileId, clock: Clock) -> Sample {
        sample(tile, clock)
    }

    fn heights(&mut self, tile: TileId, _: u64) -> [f32; 4] {
        heights(tile)
    }
}

/// What a source of the fixture has on `tile`
pub fn sample(tile: TileId, clock: Clock) -> Sample {
    let k = tile.x + 3 * tile.y + u32::from(tile.z);

    match k % 3 {
        0 => Sample::NONE,
        1 => Sample {
            front: Some(((k % 11) as u16, [0.0, 0.0, 1.0, 1.0])),
            back: None,
            fade: 1.0,
        },
        _ => Sample {
            front: Some(((k % 13) as u16, [0.25, 0.5, 0.5, 0.75])),
            back: Some(((k % 5) as u16, [0.5, 0.0, 1.0, 0.5])),
            fade: (clock.now / 400.0) as f32,
        },
    }
}

/// Where the fixture's relief has the altitudes of `tile`: none (flat) on one tile in five
pub fn heights(tile: TileId) -> [f32; 4] {
    let k = tile.x + 7 * tile.y;

    if k % 5 == 0 {
        [0.0, 0.0, 1.0, -1.0]
    } else {
        [0.125 * (k % 4) as f32, 0.25 * (k % 3) as f32, 0.5, (k % 17) as f32]
    }
}

fn object(object: Option<Object>) -> Json {
    match object {
        Some(Object::Image(id)) => json!(id),
        Some(other) => json!(format!("{other:?}")),
        None => Json::Null,
    }
}

fn list_json(list: &isard_graphic_engine::renderer::draw::DrawList) -> Json {
    json!({
        "passes": format!("{:?}", list.passes),
        "draws": list
            .draws()
            .iter()
            .map(|d| json!({
                "material": format!("{:?}", d.material),
                "mesh": d.mesh.0,
                "bindings": d.bindings.0,
                "indices": list.spans(d).iter().map(|s| format!("{s:?}")).collect::<Vec<_>>(),
                "instances": [d.instances.0, d.instances.1],
            }))
            .collect::<Vec<_>>(),
    })
}

fn ground_json(ground: &Ground, view: &isard_map::camera::View) -> Json {
    let uniforms: Vec<f32> = bytemuck::cast_slice(&ground.uniforms()).to_vec();
    let draws: Vec<Json> = ground
        .draws()
        .iter()
        .enumerate()
        .map(|(k, d)| {
            json!({
                "first": d.first,
                "count": d.count,
                "lifted": d.lifted,
                "around": d.around,
                "pools": d.pools.map(object),
                "heights": object(d.heights),
                "kept": d.kept.as_ref().map(|runs| runs.iter().map(|r| [r.start, r.end]).collect::<Vec<_>>()),
                "list": list_json(&ground.list(k, view)),
            })
        })
        .collect();

    json!({
        "draws": draws,
        "instances": ground.instances(),
        "uniforms": uniforms,
        "reliefList": list_json(&ground.relief_list(view, false)),
        "reliefListAround": list_json(&ground.relief_list(view, true)),
        "westRuns": ground
            .ground_runs(|min, _| min.x < 0.5)
            .iter()
            .map(|r| [r.start, r.end])
            .collect::<Vec<_>>(),
        "lifted": ground.ground_lifted(),
    })
}

fn record_draws(tiles_fixture: &Json) -> Json {
    let clock = Clock {
        frame: 3,
        now: 100.0,
        fade_ms: 200.0,
    };
    let look = |opacity, saturation, clip| Look {
        opacity,
        saturation,
        clip,
    };
    let mut scenes = Vec::new();

    for (name, view_name, relief, around) in [
        ("ground alone, flat, Paris z16", "paris z16 from above", None, false),
        (
            "ground alone over the relief x1.5, Alps pitched",
            "alps z12.5 pitched 70 over relief",
            Some(1.5f32),
            false,
        ),
        ("ground alone on the globe, flat", "globe z5 pitched 50", None, false),
        (
            "a stack of two rasters over the relief, then the relief round observers",
            "pyrenees z13 pitched 75 over relief",
            Some(1.0),
            true,
        ),
        (
            "a stack of three flat rasters with fog, Paris pitched",
            "paris z16.8 pitched 62 bearing -20",
            None,
            false,
        ),
    ] {
        let fixture_view = tiles_fixture["views"]
            .as_array()
            .expect("views")
            .iter()
            .find(|v| v["name"] == view_name)
            .expect("the view");
        let view = camera(&fixture_view["camera"]).view();
        let tops = tops_of(&fixture_view["tops"]);
        let mut terrain = Source {
            pool: Image::new(9, Released::default()),
            max_z: 15,
            tiles: Vec::new(),
            look: look(1.0, 1.0, [0.0, 1.0]),
        };
        let mut ground = Ground::default();
        let alone: Vec<TileId> = isard_scene::ground::select(&view, &tops, &Previous::default())
            .into_iter()
            .map(|s| s.tile)
            .collect();
        let mut recorded = json!({ "name": name, "view": view_name });

        if name.starts_with("ground alone") {
            ground.draw_ground((&view, &tops), relief.map(|e| (&mut terrain, e)), clock);
            recorded["tiles"] = tiles_json(&alone);
        } else {
            let fine: Vec<TileId> = alone.iter().map(|t| t.at_most(t.z.min(16))).collect();
            let coarse: Vec<TileId> = alone.iter().map(|t| t.at_most(t.z.saturating_sub(2))).collect();
            let mut sources = vec![
                Source {
                    pool: Image::new(1, Released::default()),
                    max_z: 12,
                    tiles: coarse,
                    look: look(0.5, 0.8, [0.0, 640.0]),
                },
                Source {
                    pool: Image::new(2, Released::default()),
                    max_z: 18,
                    tiles: fine,
                    look: look(1.0, 1.0, [0.0, 2560.0]),
                },
                Source {
                    pool: Image::new(3, Released::default()),
                    max_z: 18,
                    tiles: alone.iter().take(5).copied().collect(),
                    look: look(0.25, 0.0, [640.0, 2560.0]),
                },
            ];
            let layers = if around { 2 } else { 3 };
            let fog = (!around).then_some(([0.6, 0.7, 0.8], [1000.0, 9000.0]));
            let mut stack: Vec<&mut Source> = sources.iter_mut().take(layers).collect();

            recorded["stack"] = json!(
                stack
                    .iter()
                    .map(|s| json!({
                        "pool": object(Some(s.pool.object())),
                        "maxZ": s.max_z,
                        "tiles": tiles_json(&s.tiles),
                        "look": [s.look.opacity, s.look.saturation, s.look.clip[0], s.look.clip[1]],
                    }))
                    .collect::<Vec<_>>()
            );
            recorded["fog"] = json!(fog.map(|([r, g, b], [s, e])| [r, g, b, s, e]));
            ground.draw(&view, &mut stack, relief.map(|e| (&mut terrain, e)), clock, fog);

            if around {
                let observers: Vec<TileId> = alone
                    .iter()
                    .take(3)
                    .flat_map(|t| t.children())
                    .chain([TileId::new(13, 4100, 2990), TileId::new(12, 2049, 1494)])
                    .collect();

                recorded["around"] = tiles_json(&observers);
                ground.draw_around(&view, &observers, (&mut terrain, 1.0), clock);
            }
        }
        recorded["relief"] = json!(relief);
        recorded["recorded"] = ground_json(&ground, &view);
        scenes.push(recorded);
    }

    json!({
        "about": "The ground's draws of a frame as isard_scene::ground::Ground recorded them before slice 14.3, by \
                  legacy/crates/scene/tests/ground_record.rs: the relief's ground alone (its tiles given, as the \
                  former selection chose them in ground-tiles-in-view.json's view), a stack of raster sources over the \
                  relief or flat, the relief round a viewshed's observers. Each source's sample on a tile and the \
                  relief's heights are computed from the tile alone (k = x + 3y + z: k % 3 = 0 none, 1 a front of slot \
                  k % 11 over the whole tile, 2 a front of slot k % 13 at [0.25, 0.5, 0.5, 0.75] fading at now / 400 \
                  over a back of slot k % 5 at [0.5, 0, 1, 0.5]; heights with k = x + 7y: flat when k % 5 = 0, else \
                  [0.125 (k % 4), 0.25 (k % 3), 0.5, k % 17]); the relief's pool is image 9; clock: frame 3, now 100 \
                  ms, fade 200 ms. Recorded: each draw (instances, lifted, pools, relief, kept runs, its list), the \
                  frame's instances and uniforms (floats), the relief's lists, the runs west of the antimeridian's \
                  opposite (Mercator x < 0.5)",
        "scenes": scenes,
    })
}

#[test]
fn record_the_ground_s_characterizations() {
    if std::env::var("RECORD_GROUND").is_err() {
        return;
    }

    let raster: Json = serde_json::from_str(
        &std::fs::read_to_string(format!("{}/tests/fixtures/raster-tiles-in-view.json", root())).expect("raster"),
    )
    .expect("JSON");
    let tiles = record_tiles(&raster);
    let draws = record_draws(&tiles);
    let write = |name: &str, value: &Json| {
        std::fs::write(
            format!("{}/tests/fixtures/{name}", root()),
            serde_json::to_string_pretty(value).expect("JSON") + "\n",
        )
        .expect("written");
    };

    write("ground-tiles-in-view.json", &tiles);
    write("ground-draws.json", &draws);
}
