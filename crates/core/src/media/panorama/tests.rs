use super::*;

#[test]
fn cameras_from_numbers() {
    let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let camera: Vec<f64> = identity
        .iter()
        .copied()
        .chain([
            0.0, 0.0, 2.0, 1000.0, 1000.0, 960.0, 540.0, 0.0, 1920.0, 1080.0, 960.0, 540.0,
        ])
        .chain([0.0, 0.0, 0.0, 0.0])
        .collect();
    let s = Settings::new((2.0, 48.0, 50.0), &identity, &camera, f64::NAN, 2.0).expect("a rotation");

    assert_eq!(s.cameras.len(), 1);
    assert_eq!(s.cameras[0].limits[1], f32::MAX);
    assert!((s.radius - 1000.0).abs() < 1e-12 && (s.opacity - 1.0).abs() < 1e-6);
    assert!(Settings::new((0.0, 0.0, 0.0), &[1.0], &[], 1.0, 1.0).is_err());

    // A camera 2 m up the panorama: a point 2 m up is its origin
    let m = s.camera_matrices(&DMat4::IDENTITY)[0];

    assert!(m.transform_point3(DVec3::new(0.0, 0.0, 2.0)).length() < 1e-12);
}
