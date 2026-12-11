//! What a layer over the ground reads of the view against its characterization (`tests/fixtures/overlay-anchors.json`,
//! recorded once on the old code before slice 14.4 moved it here): the uniforms of its anchor (`overlay.wgsl`'s
//! `Anchor`, `isard_graphic_engine::renderer::overlay`, the camera given by `visible::layer_camera`), how it looks for
//! its squares in view (`visible::look`) and the ranges of items those squares hold, in order and nearest first. Views
//! flat, tilted, turned, on the globe, past the antimeridian and in relief. Read only: the fixture is the old code's.

use glam::DVec2;
use isard_geodesy::crs::mercator;
use isard_graphic_engine::renderer::overlay::{Anchor, AnchorUniforms};
use isard_graphic_engine::scene::pieces::Grid;
use isard_map::camera::visible::{Visible, layer_camera, look};
use isard_map::camera::{Camera, View};
use serde_json::{Value as Json, json};

const FIXTURE: &str = "tests/fixtures/overlay-anchors.json";

fn path() -> String {
    format!("{}/../../../{FIXTURE}", env!("CARGO_MANIFEST_DIR"))
}

/// The views: (name, lon, lat, zoom, pitch, bearing, globe)
const VIEWS: [(&str, f64, f64, f64, f64, f64, bool); 6] = [
    ("paris flat", 2.35, 48.85, 14.0, 0.0, 0.0, false),
    ("alps tilted", 6.86, 45.83, 12.5, 70.0, 30.0, false),
    ("lille zoom 21", 3.06, 50.63, 21.0, 45.0, -60.0, false),
    ("fiji antimeridian", 179.9, -17.0, 9.0, 50.0, 90.0, false),
    ("globe europe", 10.0, 45.0, 3.0, 20.0, 0.0, true),
    ("globe far side", -80.0, 0.0, 1.2, 0.0, 0.0, true),
];

fn view(&(_, lon, lat, zoom, pitch, bearing, globe): &(&str, f64, f64, f64, f64, f64, bool)) -> (Camera, View) {
    let mut camera = Camera::new(lon, lat, zoom);

    camera.width = 800.0;
    camera.height = 600.0;
    camera.pitch = pitch;
    camera.bearing = bearing;
    camera.globe = globe;

    let view = camera.view();

    (camera, view)
}

/// The layers' anchors in a view: (origin offset from the center in degrees, exaggeration, page, pick base, heights,
/// raster)
fn anchors(center: (f64, f64)) -> Vec<Anchor> {
    let at = |dlon: f64, dlat: f64| mercator(center.0 + dlon, center.1 + dlat);

    vec![
        Anchor {
            origin: at(0.0, 0.0),
            viewport: (800.0, 600.0),
            ..Anchor::default()
        },
        Anchor {
            origin: at(0.3, -0.2),
            viewport: (1600.0, 1200.0),
            page: ((12_345, 6_789), 15),
            exaggeration: 1.5,
            pick_base: 42,
            heights: (-120.0, 4_810.0),
            raster: [
                [0.25, -0.5, 4096.0, 13.0],
                [301.0, 77.0, 1.0, 0.0],
                [0.8, 0.6, 0.0, 0.0],
            ],
        },
        Anchor {
            origin: at(-4.0, 3.0),
            viewport: (800.0, 600.0),
            page: ((3, 2), 3),
            exaggeration: 1.0,
            ..Anchor::default()
        },
    ]
}

/// A grid of 24 × 18 squares around the center, the items each square holds (0 to 3)
fn grid(view: &View) -> (Grid, Vec<u32>) {
    let size = 4.0 / view.world_size * 64.0;
    let grid = Grid {
        min: view.center - DVec2::new(12.0, 9.0) * size,
        size,
        cols: 24,
        rows: 18,
    };
    let mut start = vec![0u32];

    for s in 0..grid.cols * grid.rows {
        start.push(start[s as usize] + (s * 7 + 3) % 4);
    }

    (grid, start)
}

/// What the code works out now, laid out as the fixture
fn worked_out() -> Json {
    let cases: Vec<Json> = VIEWS
        .iter()
        .map(|v| {
            let (camera, view) = view(v);
            let camera = layer_camera(&camera, &view);
            let anchors: Vec<Json> = anchors((v.1, v.2))
                .iter()
                .map(|anchor| {
                    let uniforms = AnchorUniforms::new(&camera, anchor);
                    // As f64: exact through the JSON
                    let floats: Vec<f64> = bytemuck::cast_slice::<u8, f32>(bytemuck::bytes_of(&uniforms))
                        .iter()
                        .map(|&f| f64::from(f))
                        .collect();

                    json!({
                        "origin": [anchor.origin.x, anchor.origin.y],
                        "viewport": [anchor.viewport.0, anchor.viewport.1],
                        "page": [anchor.page.0.0, anchor.page.0.1, anchor.page.1],
                        "exaggeration": f64::from(anchor.exaggeration),
                        "pickBase": anchor.pick_base,
                        "heights": [anchor.heights.0, anchor.heights.1],
                        "raster": anchor.raster.map(|row| row.map(f64::from)),
                        "uniforms": floats,
                    })
                })
                .collect();
            let (grid, start) = grid(&view);
            let looks: Vec<Json> = [(None, 0.0), (Some(1.0), 0.0), (Some(2.5), grid.size * 0.3)]
                .into_iter()
                .map(|(exaggeration, margin)| {
                    let look = look(grid.min, &view, exaggeration, margin);
                    let mut visible = Visible::default();
                    let ranges = visible.update(&grid, &start, &view, look).to_vec();
                    let squares = visible.squares().to_vec();
                    let nearest = Visible::default()
                        .update_nearest_first(&grid, &start, &view, look)
                        .to_vec();

                    json!({
                        "exaggeration": exaggeration,
                        "margin": margin,
                        "look": [look.0.0, look.0.1, look.1, look.2, look.3],
                        "squares": squares,
                        "ranges": ranges,
                        "nearestFirst": nearest,
                    })
                })
                .collect();

            json!({
                "name": v.0,
                "camera": { "lon": v.1, "lat": v.2, "zoom": v.3, "pitch": v.4, "bearing": v.5, "globe": v.6,
                            "width": 800.0, "height": 600.0 },
                "anchors": anchors,
                "grid": { "min": [grid.min.x, grid.min.y], "size": grid.size, "cols": grid.cols, "rows": grid.rows,
                          "start": start },
                "looks": looks,
            })
        })
        .collect();

    json!({
        "about": "What a layer over the ground reads of the view, recorded on the old code (isard_core::draw::overlay::AnchorUniforms, isard_scene::overlay::look, isard_core::mesh::pieces::Visible) before slice 14.4 moved it. uniforms: AnchorUniforms as 32 floats (four vec2, six vec4); look: low, high, shift, margin, far; squares and ranges of a 24 x 18 grid around the center, start[s + 1] = start[s] + (7 s + 3) % 4.",
        "tolerance": "1e-12 relative (JSON's last bit); the f32 uniforms written as f64",
        "cases": cases,
    })
}

#[test]
fn what_a_layer_over_the_ground_reads_of_the_view_is_the_old_codes() {
    let recorded = worked_out();
    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(path()).expect("the fixture")).expect("json");

    same(&fixture["cases"], &recorded["cases"], "cases");
}

/// `a` and `b` alike, their numbers within 1e-12 relative (JSON's last bit)
fn same(a: &Json, b: &Json, at: &str) {
    match (a, b) {
        (Json::Number(x), Json::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap_or(f64::NAN), y.as_f64().unwrap_or(f64::NAN));

            assert!((x - y).abs() <= 1e-12 * x.abs().max(1.0), "{at}: {x} {y}");
        }
        (Json::Array(x), Json::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{at}");
            for (k, (x, y)) in x.iter().zip(y).enumerate() {
                same(x, y, &format!("{at}[{k}]"));
            }
        }
        (Json::Object(x), Json::Object(y)) => {
            assert_eq!(x.len(), y.len(), "{at}");
            for (key, x) in x {
                if key == "nearestFirst" {
                    same(&in_order(x), &in_order(&y[key]), &format!("{at}.{key}"));
                } else {
                    same(x, &y[key], &format!("{at}.{key}"));
                }
            }
        }
        _ => assert_eq!(a, b, "{at}"),
    }
}

/// The nearest-first ranges sorted: the same ranges, whatever their order. Squares are ordered by distance bands, and a
/// square right on a band's edge falls on either side with the last bit of the platform's sine and cosine (macOS and
/// Linux disagree on the far side of the globe)
fn in_order(ranges: &Json) -> Json {
    let mut sorted = ranges.as_array().cloned().unwrap_or_default();

    sorted.sort_by_key(|r| (r[0].as_u64(), r[1].as_u64()));

    Json::Array(sorted)
}
