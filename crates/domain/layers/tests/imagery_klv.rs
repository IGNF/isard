//! KLV metadata against `tests/fixtures/klv.json`, which the SDK's tests read too: MISB ST 0601.8's example Local Set
//! read to the values the standard gives, then packets alone and from an MPEG-TS stream read, their cameras and the
//! cameras at times as the SDK's TypeScript computed them before the port.

use isard_layers::imagery::klv::{self, KlvFrame};
use isard_layers::imagery::projector::ProjectorCamera;
use isard_map::ground::AltitudeReference;
use serde_json::Value;
use std::sync::LazyLock;

/// The fixture, read once
fn fixture() -> &'static Value {
    static FIXTURE: LazyLock<Value> =
        LazyLock::new(|| serde_json::from_str(include_str!("../../../../tests/fixtures/klv.json")).unwrap());

    &FIXTURE
}

fn bytes(hex: &Value) -> Vec<u8> {
    let hex = hex.as_str().unwrap();

    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

/// Whether `read` is `expected` (a number, or absent for `None`) within the fixture's tolerance
fn check(what: &str, read: Option<f64>, expected: &Value) {
    let tolerance = fixture()["tolerance"].as_f64().unwrap();

    match (read, expected.as_f64()) {
        (None, None) => {}
        (Some(read), Some(expected)) => assert!(
            (read - expected).abs() <= tolerance * expected.abs().max(1.0),
            "{what}: read {read}, expected {expected}"
        ),
        _ => panic!("{what}: read {read:?}, expected {expected}"),
    }
}

fn check_position(what: &str, read: Option<[f64; 2]>, expected: &Value) {
    check(&format!("{what} longitude"), read.map(|p| p[0]), &expected[0]);
    check(&format!("{what} latitude"), read.map(|p| p[1]), &expected[1]);
}

fn check_frame(what: &str, frame: &KlvFrame, expected: &Value) {
    let (platform, sensor) = (&expected["platform"], &expected["sensor"]);

    check(&format!("{what} time"), Some(frame.time), &expected["time"]);
    check(&format!("{what} timestamp"), frame.timestamp, &expected["timestamp"]);
    check(&format!("{what} heading"), frame.platform.heading, &platform["heading"]);
    check(&format!("{what} pitch"), frame.platform.pitch, &platform["pitch"]);
    check(&format!("{what} platform roll"), frame.platform.roll, &platform["roll"]);
    check_position(&format!("{what} sensor"), frame.sensor.position, &sensor["position"]);
    check(&format!("{what} altitude"), frame.sensor.altitude, &sensor["altitude"]);
    check(&format!("{what} azimuth"), frame.sensor.azimuth, &sensor["azimuth"]);
    check(
        &format!("{what} elevation"),
        frame.sensor.elevation,
        &sensor["elevation"],
    );
    check(&format!("{what} sensor roll"), frame.sensor.roll, &sensor["roll"]);
    check(
        &format!("{what} fov"),
        frame.sensor.horizontal_fov,
        &sensor["horizontalFov"],
    );
    check(
        &format!("{what} vertical fov"),
        frame.sensor.vertical_fov,
        &sensor["verticalFov"],
    );
    check(
        &format!("{what} slant range"),
        frame.sensor.slant_range,
        &sensor["slantRange"],
    );

    let center = &expected["frameCenter"];

    assert_eq!(frame.frame_center.is_some(), center.is_object(), "{what}: frame center");
    check_position(
        &format!("{what} center"),
        frame.frame_center.map(|c| c.position),
        &center["position"],
    );
    check(
        &format!("{what} center altitude"),
        frame.frame_center.and_then(|c| c.altitude),
        &center["altitude"],
    );
}

fn check_camera(what: &str, camera: Option<ProjectorCamera>, expected: &Value) {
    let Some(camera) = camera else {
        assert!(expected.is_null(), "{what}: no camera, expected {expected}");

        return;
    };

    assert!(expected.is_object(), "{what}: a camera, expected none");
    check_position(what, Some(camera.position), &expected["position"]);
    assert_eq!(
        camera.altitude_reference == Some(AltitudeReference::Sea),
        expected["altitudeReference"] == "sea",
        "{what}: altitude reference"
    );

    for (name, read) in [
        ("height", camera.height),
        ("range", camera.range),
        ("direction", camera.direction),
        ("tilt", camera.tilt),
        ("roll", camera.roll),
        ("fov", camera.fov),
        ("verticalFov", camera.vertical_fov),
    ] {
        check(&format!("{what} {name}"), read, &expected[name]);
    }
}

#[test]
fn the_misb_example_local_set_reads_as_the_standard_gives_it() {
    let misb = &fixture()["misb"];
    let frames = klv::parse(&bytes(&misb["packet"]));
    let [frame] = frames.as_slice() else {
        panic!("one packet, read {}", frames.len())
    };

    for item in misb["items"].as_array().unwrap() {
        let name = item["name"].as_str().unwrap();
        let read = match name {
            "timestamp" => frame.timestamp,
            "platform.heading" => frame.platform.heading,
            "platform.pitch" => frame.platform.pitch,
            "platform.roll" => frame.platform.roll,
            "sensor.latitude" => frame.sensor.position.map(|p| p[1]),
            "sensor.longitude" => frame.sensor.position.map(|p| p[0]),
            "sensor.altitude" => frame.sensor.altitude,
            "sensor.horizontalFov" => frame.sensor.horizontal_fov,
            "sensor.verticalFov" => frame.sensor.vertical_fov,
            "sensor.azimuth" => frame.sensor.azimuth,
            "sensor.elevation" => frame.sensor.elevation,
            "sensor.roll" => frame.sensor.roll,
            "sensor.slantRange" => frame.sensor.slant_range,
            "frameCenter.latitude" => frame.frame_center.map(|c| c.position[1]),
            "frameCenter.longitude" => frame.frame_center.map(|c| c.position[0]),
            "frameCenter.altitude" => frame.frame_center.and_then(|c| c.altitude),
            other => panic!("an item of the fixture not read here: {other}"),
        };

        check(name, read, &item["value"]);
    }
}

#[test]
fn streams_read_as_the_sdk_read_them_with_their_cameras() {
    let ground = |_: [f64; 2]| Some(500.0);

    for stream in fixture()["streams"].as_array().unwrap() {
        let name = stream["name"].as_str().unwrap();
        let frames = klv::parse(&bytes(&stream["bytes"]));
        let expected = stream["frames"].as_array().unwrap();

        assert_eq!(frames.len(), expected.len(), "{name}: packets");

        for (i, (frame, expected)) in frames.iter().zip(expected).enumerate() {
            check_frame(&format!("{name} {i}"), frame, expected);
            check_camera(
                &format!("{name} {i} camera"),
                klv::camera(frame, None),
                &stream["cameras"][i],
            );
            check_camera(
                &format!("{name} {i} camera on the relief"),
                klv::camera(frame, Some(&ground)),
                &stream["camerasOnRelief"][i],
            );
        }

        for at in stream["camerasAt"].as_array().unwrap() {
            let time = at["time"].as_f64().unwrap();

            check_camera(
                &format!("{name} at {time}"),
                klv::camera_at(&frames, time, None),
                &at["camera"],
            );
        }
    }
}
