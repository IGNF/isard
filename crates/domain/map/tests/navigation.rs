//! The navigation's gestures characterized (`data/camera-trajectories.json`, its `gestures`): a drag, a zoom
//! at a point (twice, the ground grabbed kept), turns around the center and around a pivot set on what is drawn, a
//! camera the user moved settling onto relief, a camera the application set following it; each step's camera
//! recorded (Mercator center, zoom, pitch, bearing, elevation), the tolerance in the file.
//!
//! A recording of what isard's gestures do, not of what they should: the geometry itself (the ground grabbed stays
//! under the pointer, the eye does not move) is tested in `camera::interactions`, in every plane.
//! `ISARD_RECORD=1 cargo test -p isard-map --test navigation` writes the section again from the code.

use glam::DVec2;
use isard_map::camera::View;
use isard_map::ground::ReliefAltitude;
use isard_map::navigation::{Arm, ArmEnds, EyeTop, Navigation, Probes};
use serde_json::{Value as Json, json};

/// Relief flat at `relief` metres; the depth copy holds `depth` under every point, drawn from the camera's view
struct Scene {
    relief: f64,
    depth: Option<(f64, View)>,
}

impl ReliefAltitude for Scene {
    fn relief_at(&self, _: DVec2) -> Option<f64> {
        Some(self.relief)
    }
}

impl Probes for Scene {
    fn depth_at(&self, _: f64, _: f64) -> Option<(f64, View)> {
        self.depth.clone()
    }

    fn under_center(&mut self, _: DVec2) -> Option<f64> {
        None
    }

    fn arm(&mut self, _: ArmEnds) -> Option<Arm> {
        None
    }

    fn top_round_eye(&mut self, _: DVec2, _: f64) -> Option<EyeTop> {
        None
    }
}

/// An 800 × 600 camera over Paris, pitched 50°, on the ground at 100 m
fn navigation() -> Navigation {
    let mut nav = Navigation::default();

    (
        nav.camera.width,
        nav.camera.height,
        nav.camera.pitch,
        nav.camera.elevation,
    ) = (800.0, 600.0, 50.0, 100.0);
    nav
}

fn state(nav: &Navigation) -> Json {
    let c = &nav.camera;

    json!([c.center.x, c.center.y, c.zoom, c.pitch, c.bearing, c.elevation])
}

/// Each scenario's name and the camera after each of its steps
fn trajectories() -> Vec<(&'static str, Vec<Json>)> {
    let flat = Scene {
        relief: 100.0,
        depth: None,
    };
    let mut out = Vec::new();

    let mut nav = navigation();
    nav.pan((&flat, &flat), DVec2::new(300.0, 350.0), DVec2::new(500.0, 250.0));
    let first = state(&nav);
    nav.pan((&flat, &flat), DVec2::new(500.0, 250.0), DVec2::new(520.0, 240.0));
    out.push(("drag twice", vec![first, state(&nav)]));

    let mut nav = navigation();
    nav.zoom_at((&flat, &flat), 1.5, DVec2::new(600.0, 400.0));
    let first = state(&nav);
    nav.zoom_at((&flat, &flat), -0.7, DVec2::new(600.0, 400.0));
    out.push(("zoom twice at a point", vec![first, state(&nav)]));

    let mut nav = navigation();
    let pivoted = nav.set_pivot((&flat, &flat), 400.0, 300.0);
    assert!(!pivoted, "nothing drawn: no pivot");
    nav.rotate(20.0, 10.0);
    out.push(("turn around the center", vec![state(&nav)]));

    let mut nav = navigation();
    let drawn = Scene {
        relief: 100.0,
        depth: Some((0.9995, nav.camera.view())),
    };
    assert!(
        nav.set_pivot((&drawn, &drawn), 250.0, 420.0),
        "something drawn: a pivot"
    );
    nav.rotate(30.0, -5.0);
    let first = state(&nav);
    nav.rotate(-10.0, 15.0);
    out.push(("turn around a pivot", vec![first, state(&nav)]));

    let mut nav = navigation();
    nav.zoom_at((&flat, &flat), 2.0, DVec2::new(400.0, 300.0));
    let mut relief = Scene {
        relief: 340.0,
        depth: None,
    };
    nav.follow_relief(
        &Scene {
            relief: 340.0,
            depth: None,
        },
        &mut relief,
        true,
    );
    out.push(("moved by the user, settled on relief", vec![state(&nav)]));

    let mut nav = navigation();
    let mut relief = Scene {
        relief: 340.0,
        depth: None,
    };
    nav.follow_relief(
        &Scene {
            relief: 340.0,
            depth: None,
        },
        &mut relief,
        true,
    );
    out.push(("set by the application, following relief", vec![state(&nav)]));

    out
}

fn fixture_path() -> String {
    format!("{}/data/camera-trajectories.json", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn the_gestures_move_the_camera_as_recorded() {
    let computed = trajectories();
    let mut fixture: Json = std::fs::read_to_string(fixture_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}));

    if std::env::var("ISARD_RECORD").is_ok() {
        fixture["about"] = json!(
            "The camera's trajectories: each step's camera as [Mercator x, Mercator y, zoom, pitch, bearing, elevation]. `gestures`: recorded from the navigation by crates/domain/map/tests/navigation.rs (an 800 × 600 camera over Paris, pitched 50°, flat relief at 100 m)"
        );
        fixture["gestures"] = json!({
            "tolerance": 1e-9,
            "scenarios": computed.iter().map(|(name, steps)| json!({ "name": name, "steps": steps })).collect::<Vec<_>>(),
        });
        std::fs::write(fixture_path(), serde_json::to_string(&fixture).expect("JSON") + "\n").expect("written");
    }

    let gestures = &fixture["gestures"];
    let tolerance = gestures["tolerance"].as_f64().expect("a tolerance");
    let scenarios = gestures["scenarios"].as_array().expect("scenarios");

    assert_eq!(scenarios.len(), computed.len());
    for (recorded, (name, steps)) in scenarios.iter().zip(&computed) {
        assert_eq!(recorded["name"], *name);
        assert_eq!(recorded["steps"].as_array().map(Vec::len), Some(steps.len()), "{name}");
        for (k, (want, got)) in recorded["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .zip(steps)
            .enumerate()
        {
            for (w, g) in want
                .as_array()
                .expect("a state")
                .iter()
                .zip(got.as_array().expect("a state"))
            {
                let (w, g) = (w.as_f64().expect("a number"), g.as_f64().expect("a number"));

                assert!(
                    (w - g).abs() <= tolerance * w.abs().max(1.0),
                    "{name}, step {k}: {want} against {got}"
                );
            }
        }
    }
}
