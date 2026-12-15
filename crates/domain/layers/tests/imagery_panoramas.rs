//! Panoramas and projectors against `tests/fixtures/panoramas.json`, which the SDK's tests read too: a calibrated
//! panorama's frame is its attitude in the grid turned to true north by `isard-geodesy` (the one implementation, the
//! SDK's `panoramaRotation` recorded before its port), its cameras read as the engine takes them; a projector's
//! numbers read with their defaults.

use isard_geodesy::orientation::Attitude;
use isard_layers::imagery::panorama::Settings;
use isard_layers::imagery::projector::{Projector, ProjectorCamera};
use serde_json::Value;
use std::sync::LazyLock;

/// The fixture, read once
fn fixture() -> &'static Value {
    static FIXTURE: LazyLock<Value> =
        LazyLock::new(|| serde_json::from_str(include_str!("../../../../tests/fixtures/panoramas.json")).unwrap());

    &FIXTURE
}

fn numbers(value: &Value) -> Vec<f64> {
    value.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
}

#[test]
fn a_calibrated_panorama_is_turned_to_true_north_by_the_geodesy() {
    let calibrated = &fixture()["calibrated"];
    let features = calibrated["orientations"]["features"].as_array().unwrap();

    for (feature, panorama) in features.iter().zip(calibrated["panoramas"].as_array().unwrap()) {
        let properties = &feature["properties"];
        let attitude = Attitude {
            heading: properties["heading"].as_f64().unwrap(),
            pitch: properties["pitch"].as_f64().unwrap(),
            roll: properties["roll"].as_f64().unwrap(),
        };
        let north = panorama["gridNorth"].as_f64().unwrap();
        let rotation = attitude.true_north(north.to_radians()).rotation();
        // Row-major, as the page gives it
        let rows = rotation.transpose().to_cols_array();
        let recorded = numbers(&panorama["shown"]["rotation"]);

        for (k, (read, expected)) in rows.iter().zip(&recorded).enumerate() {
            assert!(
                (read - expected).abs() < 1e-9,
                "{}: [{k}] {read} != {expected}",
                panorama["id"]
            );
        }
    }
}

#[test]
fn a_panorama_shown_takes_its_cameras_as_the_page_gives_them() {
    let calibrated = &fixture()["calibrated"];

    for panorama in calibrated["panoramas"].as_array().unwrap() {
        let shown = &panorama["shown"];
        let settings = Settings::new(
            (
                shown["lon"].as_f64().unwrap(),
                shown["lat"].as_f64().unwrap(),
                shown["height"].as_f64().unwrap(),
            ),
            &numbers(&shown["rotation"]),
            &numbers(&shown["cameras"]),
            shown["radius"].as_f64().unwrap(),
            shown["opacity"].as_f64().unwrap() as f32,
        )
        .unwrap();

        assert_eq!(
            settings.cameras.len(),
            calibrated["calibrations"].as_array().unwrap().len()
        );
        assert!((settings.radius - calibrated["backgroundDistance"].as_f64().unwrap()).abs() < 1e-12);
        // The first camera's distortion has a limit (its square kept), the second none
        assert!((settings.cameras[0].limits[1] - 1450.0 * 1450.0).abs() < 1.0);
        assert_eq!(settings.cameras[1].limits[1], f32::MAX);
        // The panorama's height: the file's altitude raised by the geoid's (Lambert-93: NGF-IGN69)
        assert!(
            (shown["height"].as_f64().unwrap() - panorama["height"].as_f64().unwrap()).abs() < 1e-9,
            "the height shown is the panorama's"
        );
    }
}

#[test]
fn a_projector_takes_the_camera_of_the_page_with_its_defaults() {
    for projector in fixture()["projectors"].as_array().unwrap() {
        let camera: ProjectorCamera = serde_json::from_value(projector["camera"].clone()).unwrap();
        let size = |name: &str| {
            projector[name]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0)
        };
        let p = Projector::from_camera(&camera, Some((size("width"), size("height"))));
        // What the SDK sent before the port: longitude, latitude, height, range, heading, tilt, roll, angles of view
        // across and up, 1 for a height above sea level
        let sent = numbers(&projector["numbers"]);
        let read = [
            p.observer.position.x,
            p.observer.position.y,
            p.observer.height,
            p.observer.range,
            p.cone.heading,
            p.cone.tilt,
            p.roll,
            p.cone.across,
            p.cone.up,
            f64::from(u8::from(p.above_sea)),
        ];

        for (i, (read, sent)) in read.iter().zip(&sent).enumerate() {
            assert!((read - sent).abs() < 1e-9, "number {i}: {read}, the SDK sent {sent}");
        }
    }
}
