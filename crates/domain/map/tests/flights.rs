//! The camera's flights against the TypeScript animations they replace (`data/camera-trajectories.json`, its
//! `flights`, recorded from them before they went): each scenario's flight
//! started at time 0 from its first camera and its camera compared at each recorded time, angles modulo 360°, the
//! tolerance in the file. The fits' scenarios start from their destination, as `Navigation::framing` gives it.

use glam::DVec2;
use isard_map::camera::FitBox;
use isard_map::camera::Pose;
use isard_map::ground::ReliefAltitude;
use isard_map::navigation::flight::{Easing, Flight, FlyOptions};
use isard_map::navigation::requests::EASE_MS;
use isard_map::navigation::{Movement, Navigation};
use serde_json::Value as Json;

fn fixture() -> Json {
    let path = format!("{}/data/camera-trajectories.json", env!("CARGO_MANIFEST_DIR"));

    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON")
}

fn pose(values: &Json) -> Pose {
    let v: Vec<f64> = values
        .as_array()
        .expect("a pose")
        .iter()
        .map(|v| v.as_f64().expect("a number"))
        .collect();

    Pose {
        lon: v[0],
        lat: v[1],
        zoom: v[2],
        pitch: v[3],
        bearing: v[4],
    }
}

/// The movement a scenario's options say
fn movement(scenario: &Json) -> Movement {
    let options = &scenario["options"];
    let number = |key: &str| options[key].as_f64();
    let linear = options["easing"].as_str() == Some("linear");

    if scenario["kind"] == "fly" {
        Movement::Fly {
            viewport: scenario["viewport"].as_f64().expect("a viewport"),
            options: FlyOptions {
                curve: number("curve").unwrap_or(1.42),
                speed: number("speed").unwrap_or(1.2),
                duration: number("duration"),
                easing: if linear {
                    Easing::Sampled([0.0, 1.0].into())
                } else {
                    Easing::Bezier
                },
            },
        }
    } else {
        Movement::Ease {
            duration: number("duration").unwrap_or(600.0),
            easing: if linear {
                Easing::Sampled([0.0, 1.0].into())
            } else {
                Easing::EaseOut
            },
        }
    }
}

/// An 800 × 600 camera at `from`
fn navigation(from: Pose) -> Navigation {
    let mut nav = Navigation::default();

    (nav.camera.width, nav.camera.height) = (800.0, 600.0);
    nav.set_camera(from);
    nav
}

fn same_angle(a: f64, b: f64, tolerance: f64) -> bool {
    let d = (a - b).rem_euclid(360.0);

    d.min(360.0 - d) <= tolerance * a.abs().max(1.0)
}

#[test]
fn the_flights_move_the_camera_as_the_typescript_did() {
    let fixture = fixture();
    let flights = &fixture["flights"];
    let tolerance = flights["tolerance"].as_f64().expect("a tolerance");

    for scenario in flights["scenarios"].as_array().expect("scenarios") {
        let name = scenario["name"].as_str().expect("a name");
        let mut nav = navigation(pose(&scenario["from"]));

        if let Some(max_zoom) = scenario["maxZoom"].as_f64() {
            nav.camera.max_zoom = max_zoom;
        }
        nav.move_to(pose(&scenario["to"]), movement(scenario), 0.0);

        for step in scenario["steps"].as_array().expect("steps") {
            let step: Vec<f64> = step
                .as_array()
                .expect("a step")
                .iter()
                .map(|v| v.as_f64().expect("a number"))
                .collect();
            let flying = nav.advance_flight(step[0]);
            // The camera as the TypeScript set it, into the same limits
            let want = navigation(Pose {
                lon: step[1],
                lat: step[2],
                zoom: step[3],
                pitch: step[4],
                bearing: step[5],
            });

            let (got, want) = (nav.pose(), want.pose());

            assert!(
                (got.lon - want.lon).abs() <= tolerance * want.lon.abs().max(1.0)
                    || same_angle(got.lon, want.lon, tolerance),
                "{name} at {} ms: lon {} for {}",
                step[0],
                got.lon,
                want.lon
            );
            for (what, g, w) in [
                ("lat", got.lat, want.lat),
                ("zoom", got.zoom, want.zoom),
                ("pitch", got.pitch, want.pitch),
            ] {
                assert!(
                    (g - w).abs() <= tolerance * w.abs().max(1.0),
                    "{name} at {} ms: {what} {g} for {w}",
                    step[0]
                );
            }
            assert!(
                same_angle(got.bearing, want.bearing, tolerance),
                "{name} at {} ms: bearing",
                step[0]
            );
            // A step at the very end can fall on either side: the duration comes from logarithms and roots
            // whose last bit differs between libm builds (Linux against macOS)
            let duration = scenario["duration"].as_f64().expect("a duration");
            if (step[0] - duration).abs() > tolerance * duration {
                assert_eq!(flying, step[0] < duration, "{name} at {} ms", step[0]);
            }
        }
        assert!(
            !nav.flying() && !nav.preloading(),
            "{name}: the flight and its preload end"
        );
    }
}

/// Flat ground at sea level
struct Flat;

impl ReliefAltitude for Flat {
    fn relief_at(&self, _: DVec2) -> Option<f64> {
        Some(0.0)
    }
}

#[test]
fn a_framing_is_at_most_at_its_highest_zoom_and_a_gesture_stops_the_flight() {
    let mut nav = navigation(Pose {
        lon: 2.35,
        lat: 48.85,
        zoom: 13.0,
        pitch: 50.0,
        bearing: 0.0,
    });
    let small = FitBox {
        west: 2.349,
        south: 48.853,
        east: 2.35,
        north: 48.8536,
        bottom: 0.0,
        top: 0.0,
    };
    let framing = nav.framing(&Flat, small, [40.0; 4], (50.0, 0.0), 17.0).expect("a box");

    assert!((framing.zoom - 17.0).abs() < 1e-12);
    nav.move_to(
        framing,
        Movement::Ease {
            duration: 600.0,
            easing: Easing::EaseOut,
        },
        0.0,
    );
    assert!(nav.preloading());
    nav.rotate(10.0, 0.0);
    assert!(!nav.flying() && !nav.preloading());
}

#[test]
fn a_flight_that_only_turns_the_camera_takes_an_ease_s_time() {
    let from = Pose {
        lon: 2.35,
        lat: 48.85,
        zoom: 13.0,
        pitch: 0.0,
        bearing: 0.0,
    };
    let to = Pose {
        pitch: 60.0,
        bearing: 90.0,
        ..from
    };
    let flight = Flight::fly(from, to, 800.0, 0.0, FlyOptions::default());
    let (first, goes_on) = flight.at(0.0);

    assert_eq!((first.pitch, first.bearing, goes_on), (0.0, 0.0, true));

    assert!(flight.at(EASE_MS - 1.0).1, "still going a millisecond before the end");

    let (last, goes_on) = flight.at(EASE_MS);

    assert_eq!((last.pitch, last.bearing, goes_on), (60.0, 90.0, false));
}
