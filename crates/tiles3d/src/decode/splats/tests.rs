use super::*;

#[test]
fn quaternions_of_spz_3_come_back_whole() {
    // The identity: w largest (index 3), the others zero
    assert_eq!(smallest_three(&(3u32 << 30).to_le_bytes()), [0.0, 0.0, 0.0, 1.0]);

    // x largest (index 0); w (the last written, lowest bits) at -1/√2, y and z zero
    let bits: u32 = 0x3ff;
    let q = smallest_three(&bits.to_le_bytes());

    assert!((q[3] + std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6, "{q:?}");
    assert!((q[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6, "{q:?}");
    assert_eq!([q[1], q[2]], [0.0, 0.0]);
}

#[test]
fn a_rotated_splat_turns_its_covariance() {
    let stored = Stored {
        centers: vec![[1.0, 2.0, 3.0]],
        rotations: vec![[0.0, 0.0, 0.0, 1.0]],
        scales: vec![[2.0, 1.0, 1.0]],
        colors: vec![[1.0, 0.5, 0.0]],
        opacities: vec![0.5],
    };
    // A quarter turn about z: x into y
    let (splats, centers) = stored.to_world(&DMat4::from_rotation_z(std::f64::consts::FRAC_PI_2));
    let [xx, xy, xz, yy, yz, zz] = splats.covariances[0];

    assert!((xx - 1.0).abs() < 1e-6 && (yy - 4.0).abs() < 1e-6 && (zz - 1.0).abs() < 1e-6);
    assert!(xy.abs() < 1e-6 && xz.abs() < 1e-6 && yz.abs() < 1e-6);
    assert!((centers[0] - DVec3::new(-2.0, 1.0, 3.0)).length() < 1e-9);
    assert_eq!(splats.colors[0], [255, 128, 0, 128]);
}
