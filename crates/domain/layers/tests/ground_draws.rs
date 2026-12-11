//! The renderer's ground (`isard_graphic_engine::renderer::ground`) against its characterization
//! (`tests/fixtures/ground-draws.json`, recorded on the scene's ground before slice 14.3): the relief's ground alone
//! over the tiles given, stacks of raster sources over the relief or flat, the relief round a viewshed's observers
//! (`xyz::ground::draw_around`); the same draws, instances, uniforms, lists and runs. Here because the views and the
//! observers' tiles are the map's, the ground the graphic engine's.

use isard_graphic_engine::renderer::draw::DrawList;
use isard_graphic_engine::renderer::ground::{Clock, Ground, GroundSource, Look};
use isard_graphic_engine::renderer::pages::{Sample, Tile};
use isard_layers::xyz::ground::{draw_around, ground_view};
use isard_map::camera::Camera;
use isard_map::camera::tiles::TileId;
use isard_rhi::memory::{Image, Object, Released};
use serde_json::{Value as Json, json};

fn fixture(name: &str) -> Json {
    let path = format!("{}/../../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));

    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON")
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

fn tiles(value: &Json) -> Vec<Tile> {
    let tiles: Vec<[u32; 3]> = serde_json::from_value(value.clone()).expect("tiles");

    tiles.into_iter().map(|[z, x, y]| (z as u8, x, y)).collect()
}

/// A source of the fixture: what it has on a tile and where the relief's altitudes of a tile are, both computed from
/// the tile alone (the fixture's `about`)
struct Source {
    pool: Image,
    max_z: u8,
    tiles: Vec<Tile>,
    look: Look,
}

impl GroundSource for Source {
    fn pool(&self) -> &Image {
        &self.pool
    }

    fn max_z(&self) -> u8 {
        self.max_z
    }

    fn tiles(&self) -> &[Tile] {
        &self.tiles
    }

    fn look(&self) -> Look {
        self.look
    }

    fn sample(&mut self, (z, x, y): Tile, clock: Clock) -> Sample {
        let k = x + 3 * y + u32::from(z);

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

    fn heights(&mut self, (_, x, y): Tile, _: u64) -> [f32; 4] {
        let k = x + 7 * y;

        if k.is_multiple_of(5) {
            [0.0, 0.0, 1.0, -1.0]
        } else {
            [0.125 * (k % 4) as f32, 0.25 * (k % 3) as f32, 0.5, (k % 17) as f32]
        }
    }
}

fn object(object: Option<Object>) -> Json {
    match object {
        Some(Object::Image(id)) => json!(id),
        Some(other) => json!(format!("{other:?}")),
        None => Json::Null,
    }
}

fn list_json(list: &DrawList) -> Json {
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
                "list": list_json(&ground.list(k, &ground_view(view))),
            })
        })
        .collect();

    json!({
        "draws": draws,
        "instances": ground.instances(),
        "uniforms": uniforms,
        "reliefList": list_json(&ground.relief_list(false)),
        "reliefListAround": list_json(&ground.relief_list(true)),
        "westRuns": ground
            .ground_runs(|min, _| min.x < 0.5)
            .iter()
            .map(|r| [r.start, r.end])
            .collect::<Vec<_>>(),
        "lifted": ground.ground_lifted(),
    })
}

#[test]
fn the_ground_records_the_draws_the_scene_s_ground_recorded() {
    let views = fixture("ground-tiles-in-view.json");
    let clock = Clock {
        frame: 3,
        now: 100.0,
        fade_ms: 200.0,
    };

    for scene in fixture("ground-draws.json")["scenes"].as_array().expect("scenes") {
        let recorded_view = views["views"]
            .as_array()
            .expect("views")
            .iter()
            .find(|v| v["view"] == scene["view"] || v["name"] == scene["view"])
            .expect("the view");
        let view = camera(&recorded_view["camera"]).view();
        let relief = scene["relief"].as_f64().map(|e| e as f32);
        let mut terrain = Source {
            pool: Image::new(9, Released::default()),
            max_z: 15,
            tiles: Vec::new(),
            look: Look {
                opacity: 1.0,
                saturation: 1.0,
                clip: [0.0, 1.0],
            },
        };
        let mut ground = Ground::default();

        if scene.get("stack").is_none() {
            ground.draw_ground(
                &ground_view(&view),
                &tiles(&scene["tiles"]),
                relief.map(|e| (&mut terrain, e)),
                clock,
            );
        } else {
            let mut sources: Vec<Source> = scene["stack"]
                .as_array()
                .expect("stack")
                .iter()
                .map(|s| {
                    let look: [f32; 4] = serde_json::from_value(s["look"].clone()).expect("look");

                    Source {
                        pool: Image::new(s["pool"].as_u64().expect("pool") as u32, Released::default()),
                        max_z: s["maxZ"].as_u64().expect("level") as u8,
                        tiles: tiles(&s["tiles"]),
                        look: Look {
                            opacity: look[0],
                            saturation: look[1],
                            clip: [look[2], look[3]],
                        },
                    }
                })
                .collect();
            let fog = scene["fog"].as_array().map(|f| {
                let n = |i: usize| f[i].as_f64().expect("fog") as f32;

                ([n(0), n(1), n(2)], [n(3), n(4)])
            });
            let mut stack: Vec<&mut Source> = sources.iter_mut().collect();

            ground.draw(
                &ground_view(&view),
                &mut stack,
                relief.map(|e| (&mut terrain, e)),
                clock,
                fog,
            );

            if let Some(around) = scene.get("around") {
                let observers: Vec<TileId> = tiles(around)
                    .into_iter()
                    .map(|(z, x, y)| TileId::new(z, x, y))
                    .collect();

                draw_around(&mut ground, &view, &observers, (&mut terrain, 1.0), clock);
            }
        }

        assert!(ground_json(&ground, &view) == scene["recorded"], "{}", scene["name"]);
    }
}
