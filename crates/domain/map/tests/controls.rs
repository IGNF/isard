//! The user's controls against the page's, recorded from the TypeScript controls before they moved here
//! (`data/camera-trajectories.json`, `controls`): the camera a key asks for, a fling's inertia, the wheel's
//! eased zoom and the street-level flight, frame by frame at 60 Hz.

use glam::{DVec2, DVec3};
use isard_geodesy::body::Body;
use isard_map::camera::FirstPerson;
use isard_map::camera::Pose;
use isard_map::camera::View;
use isard_map::ground::ReliefAltitude;
use isard_map::navigation::controls::{
    Controls, Finger, Key, Scroll, TwoFingers, eye_dragged, flown, pinched, recognize_two_finger_gesture, wheel_zoom,
};
use isard_map::navigation::{Arm, ArmEnds, EyeTop, Navigation, Probes};
use serde_json::Value;

const FRAME: f64 = 1000.0 / 60.0;
const TOLERANCE: f64 = 1e-9;

/// Flat ground at 0, nothing drawn on it
struct Bare;

impl ReliefAltitude for Bare {
    fn relief_at(&self, _: DVec2) -> Option<f64> {
        Some(0.0)
    }
}

impl Probes for Bare {
    fn depth_at(&self, _: f64, _: f64) -> Option<(f64, View)> {
        None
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

fn recorded() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/data/camera-trajectories.json");
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON");

    fixture["controls"].clone()
}

fn numbers(value: &Value) -> Vec<f64> {
    value
        .as_array()
        .expect("an array")
        .iter()
        .map(|v| v.as_f64().expect("a number"))
        .collect()
}

fn close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() <= TOLERANCE * b.abs().max(1.0), "{what}: {a} against {b}");
}

#[test]
fn keys_ask_for_the_pages_camera() {
    let controls = recorded();
    let camera = &controls["camera"];
    let center = numbers(&camera["center"]);
    let pose = Pose {
        lon: center[0],
        lat: center[1],
        zoom: camera["zoom"].as_f64().unwrap(),
        pitch: camera["pitch"].as_f64().unwrap(),
        bearing: camera["bearing"].as_f64().unwrap(),
    };

    for case in controls["keys"].as_array().unwrap() {
        let key = Key::named(case["key"].as_str().unwrap()).expect("a key");
        let asked = key.camera(case["shift"].as_bool().unwrap(), pose, None);
        let page = &case["asked"];
        let center = page.get("center").map(numbers);
        let pairs = [
            (asked.lon, center.as_ref().map(|c| c[0]), "lon"),
            (asked.lat, center.as_ref().map(|c| c[1]), "lat"),
            (asked.zoom, page.get("zoom").and_then(Value::as_f64), "zoom"),
            (asked.pitch, page.get("pitch").and_then(Value::as_f64), "pitch"),
            (asked.bearing, page.get("bearing").and_then(Value::as_f64), "bearing"),
        ];

        for (ours, theirs, what) in pairs {
            match (ours, theirs) {
                (Some(a), Some(b)) => close(a, b, &format!("{} {what}", case["key"])),
                (a, b) => assert_eq!(a.is_some(), b.is_some(), "{} {what}", case["key"]),
            }
        }
    }
}

#[test]
fn a_fling_glides_as_on_the_page() {
    let inertia = &recorded()["inertia"];
    let release = numbers(&inertia["release"]);
    let mut controls = Controls::default();

    for step in inertia["trail"].as_array().unwrap() {
        let [t, dx, dy] = numbers(step)[..] else {
            panic!("a step")
        };

        controls.dragged(t, DVec2::new(dx, dy));
    }
    assert!(controls.release(release[0], DVec2::new(release[1], release[2])));

    let pans = inertia["pans"].as_array().unwrap();

    for (i, recorded) in pans.iter().enumerate() {
        let (from, to) = controls.step(release[0] + (i + 1) as f64 * FRAME).pan.expect("a pan");

        for (ours, theirs) in [from.x, from.y, to.x, to.y].into_iter().zip(numbers(recorded)) {
            close(ours, theirs, &format!("pan {i}"));
        }
    }
    assert!(!controls.going(), "the fling stops where the page's did");
}

#[test]
fn wheel_notches_ease_as_on_the_page() {
    let wheel = &recorded()["wheel"];
    let notches = numbers(&wheel["notches"]);
    let at = numbers(&wheel["at"]);
    let at = DVec2::new(at[0], at[1]);
    let mut controls = Controls::default();
    let mut zooms = Vec::new();
    let mut frame = 0;
    let mut run = |controls: &mut Controls, frames: usize| {
        for _ in 0..frames {
            if !controls.going() {
                return;
            }
            zooms.push(controls.step(1000.0 + f64::from(frame) * FRAME).zoom.expect("a zoom").0);
            frame += 1;
        }
    };

    close(wheel_zoom(100.0, 1.0), notches[0], "a notch");
    controls.wheel(notches[0], at);
    run(&mut controls, 2);
    controls.wheel(notches[1], at);
    run(&mut controls, 120);

    let page = numbers(&wheel["zooms"]);

    assert_eq!(zooms.len(), page.len());
    for (i, (ours, theirs)) in zooms.into_iter().zip(page).enumerate() {
        close(ours, theirs, &format!("zoom {i}"));
    }
}

#[test]
fn the_street_level_eye_flies_as_on_the_page() {
    let flight = &recorded()["flight"];
    let eye = &flight["eye"];
    let start = numbers(&eye["lonLat"]);
    let mut at = (
        Pose {
            lon: start[0],
            lat: start[1],
            zoom: 20.0,
            pitch: eye["pitch"].as_f64().unwrap(),
            bearing: eye["bearing"].as_f64().unwrap(),
        },
        FirstPerson {
            height: eye["height"].as_f64().unwrap(),
            fov: 75.0,
        },
    );
    let mut controls = Controls::default();

    for code in flight["keys"].as_array().unwrap() {
        assert!(controls.fly_key(code.as_str().unwrap(), true, 1.0));
    }
    for (i, recorded) in flight["eyes"].as_array().unwrap().iter().enumerate() {
        let (direction, seconds) = controls.step(1000.0 + i as f64 * FRAME).fly.expect("a step");

        assert_eq!(direction, DVec3::new(1.0, 0.0, 1.0));
        at = flown(at, direction, seconds, &recorded_body(), 0.0);
        for (ours, theirs) in [at.0.lon, at.0.lat, at.1.height].into_iter().zip(numbers(recorded)) {
            close(ours, theirs, &format!("eye {i}"));
        }
    }
}

/// The body the flight was recorded over: a degree of 111 320 m, where the Earth's is 111 319.49
fn recorded_body() -> Body {
    Body {
        radius: 111_320.0 * 360.0 / std::f64::consts::TAU,
        ..Body::EARTH
    }
}

#[test]
fn shift_pressed_mid_flight_speeds_it_up_at_once_as_on_the_page() {
    let flight = &recorded()["flight"];
    let shift = &flight["shift"];
    let eye = &flight["eye"];
    let start = numbers(&eye["lonLat"]);
    let mut at = (
        Pose {
            lon: start[0],
            lat: start[1],
            zoom: 20.0,
            pitch: eye["pitch"].as_f64().unwrap(),
            bearing: eye["bearing"].as_f64().unwrap(),
        },
        FirstPerson {
            height: eye["height"].as_f64().unwrap(),
            fov: 75.0,
        },
    );
    let (pressed, released) = (shift["pressed"].as_u64().unwrap(), shift["released"].as_u64().unwrap());
    let mut controls = Controls::default();

    for code in shift["keys"].as_array().unwrap() {
        assert!(controls.fly_key(code.as_str().unwrap(), true, 1.0));
    }
    for (i, recorded) in shift["eyes"].as_array().unwrap().iter().enumerate() {
        // Shift's own key events, as the page hands them over (`KeyboardEvent.code`)
        if i as u64 == pressed {
            assert!(!controls.fly_key("ShiftLeft", true, 4.0));
        }
        if i as u64 == released {
            assert!(!controls.fly_key("ShiftLeft", false, 1.0));
        }

        let (direction, seconds) = controls.step(1000.0 + i as f64 * FRAME).fly.expect("a step");

        at = flown(at, direction, seconds, &recorded_body(), 0.0);
        for (ours, theirs) in [at.0.lon, at.0.lat, at.1.height].into_iter().zip(numbers(recorded)) {
            close(ours, theirs, &format!("eye {i}"));
        }
    }
}

fn point(value: &Value) -> DVec2 {
    let xy = numbers(value);

    DVec2::new(xy[0], xy[1])
}

#[test]
fn two_finger_gestures_are_recognised_as_on_the_page() {
    let finger = |f: &Value| Finger {
        at: point(&f["point"]),
        moved: point(&f["moved"]),
    };

    for case in recorded()["touch"]["told"].as_array().unwrap() {
        let recognised = recognize_two_finger_gesture(finger(&case["a"]), finger(&case["b"]));
        let expected = match case["told"].as_str() {
            Some("tilt") => Some(TwoFingers::Tilt),
            Some("pinch") => Some(TwoFingers::Pinch),
            _ => None,
        };

        assert_eq!(recognised, expected, "{case}");
    }
}

#[test]
fn a_pinch_pans_zooms_and_turns_as_on_the_page() {
    for case in recorded()["touch"]["pinches"].as_array().unwrap() {
        let (from_mid, to_mid, spread, turned) =
            pinched(point(&case["from"]), point(&case["to"]), point(&case["other"]));
        let pan = numbers(&case["pan"]);

        for (got, want) in [from_mid.x, from_mid.y, to_mid.x, to_mid.y].into_iter().zip(pan) {
            close(got, want, "the midpoint's pan");
        }
        close(spread.log2(), case["zoom"].as_f64().unwrap(), "the pinch's zoom");
        close(-turned, case["bearing"].as_f64().unwrap(), "the pinch's turn");
    }
}

#[test]
fn two_fingers_moving_together_tilt_the_camera_as_on_the_page() {
    // Both fingers moved by as much since the gesture began: a tilt
    let finger = |x: f64| Finger {
        at: DVec2::new(x, 300.0),
        moved: DVec2::new(0.0, 9.0),
    };

    for case in recorded()["touch"]["tilt"].as_array().unwrap() {
        let mut nav = Navigation::default();

        nav.camera.pitch = 30.0;

        let to = DVec2::new(300.0, 300.0 + case["dy"].as_f64().unwrap());

        nav.two_fingers(
            (&Bare, &Bare),
            finger(300.0),
            to,
            finger(500.0),
            case["speed"].as_f64().unwrap(),
        );

        close(nav.camera.pitch, 30.0 + case["pitch"].as_f64().unwrap(), "the tilt");
        close(nav.camera.bearing, 0.0, "no turn");
    }
}

#[test]
fn the_street_level_eye_turns_and_narrows_as_on_the_page() {
    let street = &recorded()["street"];

    for case in street["drags"].as_array().unwrap() {
        let eye = &case["eye"];
        let at = Pose {
            lon: 2.35,
            lat: 48.85,
            zoom: 20.0,
            bearing: eye["bearing"].as_f64().unwrap(),
            pitch: eye["pitch"].as_f64().unwrap(),
        };
        let turned = eye_dragged(
            at,
            eye["fov"].as_f64().unwrap(),
            point(&case["move"]),
            case["height"].as_f64().unwrap(),
        );

        close(turned.bearing, case["bearing"].as_f64().unwrap(), "the eye's bearing");
        close(turned.pitch, case["pitch"].as_f64().unwrap(), "the eye's pitch");
    }
    for case in street["wheels"].as_array().unwrap() {
        let scroll = Scroll::of_dom(
            case["deltaY"].as_f64().unwrap(),
            case["deltaMode"].as_u64().unwrap() as u32,
        );
        let mut nav = Navigation::default();
        let at = Pose {
            lon: 2.35,
            lat: 48.85,
            zoom: 20.0,
            pitch: 90.0,
            bearing: 0.0,
        };
        let eye = FirstPerson {
            height: 1.7,
            fov: case["fov"].as_f64().unwrap(),
        };

        nav.set_first_person(at, eye, 0.0);
        nav.wheel((&Bare, &Bare), scroll, DVec2::new(400.0, 300.0), 1.0);

        let (_, narrowed) = nav.first_person().expect("still at street level");

        close(narrowed.fov, case["after"].as_f64().unwrap(), "the eye's field of view");
        assert!(!nav.controls_going(), "no zoom of the map eased meanwhile");
    }
}
