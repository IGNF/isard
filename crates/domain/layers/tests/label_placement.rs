//! The labels' placement characterized before it moves to the target (`tests/fixtures/label-placement.json`): 300
//! labels of every kind (at a point, along a line, repeated along their street, with an optional icon, allowed to
//! overlap, a text curved along its line) placed for recorded views over Paris (flat, tilted and turned, zoomed out,
//! on the globe tilted, under the layer's smallest zoom, a pixel aside). Per view, what each label shows, its angle and its
//! scales, and each curved glyph's offset and angle; a placement worked out over several frames gives the same.
//! `ISARD_RECORD_LABELS=1` writes the fixture again.

use glam::DVec2;
use isard_graphic_engine::renderer::collisions::BoxGrid;
use isard_layers::labels::placement::{LABEL_FLOATS, Labels, QUAD_FLOATS, Scene, build, flag, text_style};
use isard_map::camera::Camera;
use serde_json::{Value, json};

const PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../tests/fixtures/label-placement.json"
);
const LABELS: usize = 300;
/// The glyphs of a curved text
const CURVED_GLYPHS: usize = 4;

/// Numbers in [0, 1) from a fixed seed (xorshift), the same on every machine
fn noise(n: usize) -> Vec<f64> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;

    (0..n)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;

            (state >> 11) as f64 / (1u64 << 53) as f64
        })
        .collect()
}

fn camera(zoom: f64, pitch: f64, bearing: f64, globe: bool) -> Camera {
    let mut c = Camera::new(2.35, 48.85, zoom);

    c.width = 1280.0;
    c.height = 800.0;
    c.pitch = pitch;
    c.bearing = bearing;
    c.globe = globe;

    c
}

/// The labels' arrays as a page gives them
struct Arrays {
    anchors: Vec<f64>,
    boxes: Vec<f32>,
    styles: Vec<f32>,
    quads: Vec<f32>,
    /// The lines of the curved texts
    paths: Vec<f64>,
}

fn arrays() -> Arrays {
    let at = camera(16.0, 0.0, 0.0, false);
    let pixel = 1.0 / at.world_size();
    let r = noise(LABELS * 4);
    let (mut anchors, mut boxes, mut styles, mut quads, mut paths) = (vec![], vec![], vec![], vec![], vec![]);

    for (i, &[x, y, w, turn]) in r.as_chunks::<4>().0.iter().enumerate() {
        let anchor = at.center + DVec2::new((x - 0.5) * 1600.0, (y - 0.5) * 1000.0) * pixel;
        let half = (30.0 + w * 90.0) as f32 / 2.0;
        let direction = DVec2::from_angle(turn * std::f64::consts::TAU);
        let mut style = text_style([0.0, 0.0, 0.0, 1.0], [1.0; 4], 1.0);
        let kind = i % 6;
        let along = matches!(kind, 1 | 4 | 5);

        style[9] = match kind {
            1 | 4 => flag::TEXT | flag::TEXT_ALONG,
            2 => flag::TEXT | flag::ICON | flag::TEXT_OPTIONAL,
            3 => flag::TEXT | flag::TEXT_ALLOW_OVERLAP,
            5 if i % 12 == 5 => flag::TEXT | flag::TEXT_ALONG | flag::TEXT_CURVED,
            5 => flag::TEXT | flag::TEXT_ALONG | flag::TEXT_CURVED | flag::TEXT_ON_GROUND,
            _ => flag::TEXT,
        } as f32;
        if along {
            style[10] = direction.x as f32;
            style[11] = direction.y as f32;
        }
        if kind == 2 {
            style[20..24].copy_from_slice(&[-10.0, -30.0, 10.0, -10.0]);
        }
        if kind == 4 {
            // Fifty street names, each shown once within 120 px
            style[37] = (i % 50 + 1) as f32;
            style[38] = 120.0;
        }
        // The line a curved text follows: five points bending by `turn`, its anchor the third
        let line: Vec<DVec2> = (-2..=2)
            .map(|k| {
                let k = f64::from(k);

                anchor + (direction * k * 40.0 + direction.perp() * k * k * 6.0 * (turn - 0.5)) * pixel
            })
            .collect();

        if kind == 5 {
            paths.extend([5.0, 2.0]);
            paths.extend(line.iter().flat_map(|p| [p.x, p.y]));
            for g in 0..CURVED_GLYPHS {
                let x = -half + g as f32 * half / 2.0;
                let mut quad = [0f32; QUAD_FLOATS];

                quad[..5].copy_from_slice(&[i as f32, x, -7.0, half / 2.0, 14.0]);
                quad[9] = 1.0;
                quads.extend(quad);
            }
        } else {
            paths.extend([0.0, 0.0]);
        }
        anchors.extend([anchor.x, anchor.y]);
        boxes.extend([-half, -7.0, half, 7.0]);
        styles.extend(style);
    }
    assert_eq!(styles.len(), LABELS * LABEL_FLOATS);

    Arrays {
        anchors,
        boxes,
        styles,
        quads,
        paths,
    }
}

/// What a placement shows: per label its state (`Labels::visible`), per curved glyph its offset and angle
fn placed(labels: &Labels) -> Value {
    let round = |v: &f32| (f64::from(*v) * 1e4).round() / 1e4;

    json!({
        "shown": labels.visible.as_chunks::<4>().0.iter().filter(|s| s[0] > 0.0).count(),
        "states": labels.visible.iter().map(round).collect::<Vec<_>>(),
        "glyphs": labels.glyph_state.iter().map(round).collect::<Vec<_>>(),
    })
}

fn labels() -> Labels {
    let a = arrays();
    let built = build(&a.anchors, &a.boxes, &a.styles, &a.quads, &a.paths);
    let mut labels = Labels::default();

    labels.style.min_zoom = 13.0;
    labels.set(built.labels, built.quads.len(), built.curved);

    labels
}

#[test]
fn labels_place_as_recorded() {
    let views = [
        ("flat z16", camera(16.0, 0.0, 0.0, false)),
        ("tilted 60° turned 30° z16", camera(16.0, 60.0, 30.0, false)),
        ("flat z14", camera(14.0, 0.0, 0.0, false)),
        ("globe tilted 45° z15", camera(15.0, 45.0, 0.0, true)),
        ("under the smallest zoom z12", camera(12.0, 0.0, 0.0, false)),
        ("a pixel aside z16", {
            let mut c = camera(16.0, 0.0, 0.0, false);

            c.center.x += 1.0 / c.world_size();
            c
        }),
    ];
    let mut recorded = Vec::new();

    for (name, camera) in &views {
        let view = camera.view();
        let scene = Scene {
            camera,
            view: &view,
            relief: None,
            copies: &[],
        };
        let mut whole = labels();

        whole.place(&scene, &mut BoxGrid::new(camera.width, camera.height), true);

        // The same placement over several frames, 25 labels a step
        let mut stepped = labels();
        let mut grid = BoxGrid::new(camera.width, camera.height);
        let mut steps = 0;

        loop {
            let mut count = 0;

            steps += 1;
            if stepped.place_step(&scene, &mut grid, &mut || {
                count += 1;
                count > 25
            }) {
                break;
            }
        }
        stepped.commit();
        assert_eq!(placed(&stepped), placed(&whole), "{name}: stepped over {steps} steps");
        recorded.push(json!({ "view": name, "placed": placed(&whole) }));
    }

    let recorded = json!({ "labels": LABELS, "views": recorded });

    if std::env::var_os("ISARD_RECORD_LABELS").is_some() {
        std::fs::write(PATH, serde_json::to_string_pretty(&recorded).unwrap() + "\n").unwrap();
    }
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(PATH).unwrap_or_default()).unwrap_or_default();

    assert!(
        fixture == recorded,
        "{PATH} differs: record it again with ISARD_RECORD_LABELS=1 if the change is meant"
    );
}
