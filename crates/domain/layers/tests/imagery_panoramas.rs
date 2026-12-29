//! Panoramas and projectors against `tests/fixtures/panoramas.json`, which the SDK's tests read too: a calibrated
//! panorama's frame is its attitude in the grid turned to true north by `isard-geodesy` (the one implementation, read
//! by `imagery::read` and checked against the SDK's frames recorded before its port), its cameras read as the engine
//! takes them; a projector's
//! numbers read with their defaults.

use glam::DVec2;
use isard_geodesy::crs::Crs;
use isard_geodesy::orientation::Attitude;
use isard_layers::imagery::panorama::Settings;
use isard_layers::imagery::projector::{Projector, ProjectorCamera};
use isard_layers::imagery::read::{self, CameraCalibration};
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
    let panoramas = calibrated["panoramas"].as_array().unwrap();

    assert_eq!(features.len(), panoramas.len());
    for (feature, panorama) in features.iter().zip(panoramas) {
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

        assert_eq!(recorded.len(), rows.len());
        for (k, (read, expected)) in rows.iter().zip(&recorded).enumerate() {
            assert!(
                (read - expected).abs() < 1e-9,
                "{}: [{k}] {read} != {expected}",
                panorama["id"]
            );
        }
    }
}

/// The cameras of the SDK's 25 numbers each (recorded before the port): rotation (row-major), position, focal x and
/// y, center x and y, skew, width, height, the distortion's principal point, its r³, r⁵, r⁷ coefficients, its limit
fn recorded_cameras(numbers: &[f64]) -> Vec<CameraCalibration> {
    numbers
        .as_chunks::<25>()
        .0
        .iter()
        .map(|c| CameraCalibration {
            id: read::Id::Number(0.0),
            rotation: c[..9].try_into().unwrap(),
            position: [c[9], c[10], c[11]],
            projection: [c[12], c[16], c[14], 0.0, c[13], c[15], 0.0, 0.0, 1.0],
            size: [c[17], c[18]],
            distortion: Some(read::Distortion {
                pps: [c[19], c[20]],
                poly357: [c[21], c[22], c[23]],
                limit: Some(c[24]),
            }),
        })
        .collect()
}

#[test]
fn a_calibrated_set_is_read_as_the_sdk_placed_it() {
    let calibrated = &fixture()["calibrated"];
    let read = read::orientations(&calibrated["orientations"].to_string()).unwrap();
    // The page's part, through the geodesy module: the positions to longitudes and latitudes, the grid's north there
    let crs = Crs::from_name(&read.crs).unwrap();
    let cameras = read::calibrations(&calibrated["calibrations"].to_string()).unwrap();
    let geoid = calibrated["geoidHeight"].as_f64().unwrap();
    let panoramas = calibrated["panoramas"].as_array().unwrap();

    assert_eq!(read.crs, "EPSG:2154");
    // The 3 panoramas of the file, each seen by its 2 cameras
    assert_eq!((read.panoramas.len(), panoramas.len(), cameras.len()), (3, 3, 2));
    for (place, panorama) in read.panoramas.iter().zip(panoramas) {
        let shown = &panorama["shown"];
        let [x, y, altitude] = place.position;
        let lon_lat = crs.inverse(DVec2::new(x, y)).to_array();
        let (heading, rotation) =
            read::to_true_north(place.attitude, crs.convergence(lon_lat[0], lon_lat[1]).to_degrees());

        assert!((lon_lat[0] - shown["lon"].as_f64().unwrap()).abs() < 1e-9);
        assert!((lon_lat[1] - shown["lat"].as_f64().unwrap()).abs() < 1e-9);
        assert!((altitude + geoid - shown["height"].as_f64().unwrap()).abs() < 1e-6);
        // The heading from true north: the file's, the grid's north added (#508; pitch and roll move it a little)
        let expected = panorama["heading"].as_f64().unwrap() + panorama["gridNorth"].as_f64().unwrap();
        let apart = (heading - expected).rem_euclid(360.0);

        assert!(apart.min(360.0 - apart) < 0.1, "{heading} {expected}");

        let expected = numbers(&shown["rotation"]);

        assert_eq!(rotation.len(), expected.len());
        for (read, expected) in rotation.iter().zip(expected) {
            assert!((read - expected).abs() < 1e-9);
        }

        let settings = Settings::new(
            (lon_lat[0], lon_lat[1], altitude + geoid),
            &rotation,
            &cameras,
            calibrated["backgroundDistance"].as_f64().unwrap(),
            1.0,
        )
        .unwrap();
        let recorded = Settings::new(
            (0.0, 0.0, 0.0),
            &rotation,
            &recorded_cameras(&numbers(&shown["cameras"])),
            1.0,
            1.0,
        )
        .unwrap();

        assert_eq!(settings.cameras.len(), recorded.cameras.len());
        for (read, sent) in settings.cameras.iter().zip(&recorded.cameras) {
            assert!(read.rotation.abs_diff_eq(sent.rotation, 1e-12));
            assert!((read.position - sent.position).length() < 1e-12);
            assert_eq!(
                (read.intrinsics, read.size, read.distortion),
                (sent.intrinsics, sent.size, sent.distortion)
            );
        }
        // The first camera's distortion has a limit (its square kept), the second none
        assert!((settings.cameras[0].limits[1] - 1450.0 * 1450.0).abs() < 1.0);
        assert_eq!(settings.cameras[1].limits[1], f32::MAX);
    }
}

#[test]
fn a_photo_camera_is_the_one_the_sdk_made() {
    for photo in fixture()["photoCameras"].as_array().unwrap() {
        let read = CameraCalibration::photo(photo["heading"].as_f64().unwrap()).camera();
        let sent = recorded_cameras(&numbers(&photo["numbers"]))[0].camera();

        assert!(read.rotation.abs_diff_eq(sent.rotation, 1e-12));
        assert_eq!(read.intrinsics, [0.0; 4]);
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
            f64::from(u8::from(p.reference == isard_map::ground::AltitudeReference::Sea)),
        ];

        assert_eq!(read.len(), sent.len());
        for (i, (read, sent)) in read.iter().zip(&sent).enumerate() {
            assert!((read - sent).abs() < 1e-9, "number {i}: {read}, the SDK sent {sent}");
        }
    }
}
