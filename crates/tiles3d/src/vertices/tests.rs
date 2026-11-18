use super::*;
use crate::decode::oct_decode;
use pointcloud::points::{COLOR, INTENSITY, RETURNS};

#[test]
fn oct_encoding_goes_back_and_forth() {
    for n in [
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        [1.0, 0.0, 0.0],
        [0.6, -0.48, 0.64],
        [-0.36, 0.48, -0.8],
    ] {
        let [x, y] = oct_encode(n);
        let back = oct_decode(x, y);
        let dot: f32 = n.iter().zip(back).map(|(a, b)| a * b).sum();

        assert!(dot > 0.999, "{n:?} → {back:?}");
    }
}

#[test]
fn tile_points_carry_their_normals() {
    let tile = Points {
        positions: vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
        colors: vec![[10, 20, 30, 255], [40, 50, 60, 128]],
        normals: vec![[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
    };
    let v = points(&tile);

    assert_eq!(v.len(), 2 * STRIDE);
    assert_eq!(&v[COLOR..COLOR + 4], &[10, 20, 30, 0]);
    assert_eq!(v[RETURNS], 1);
    assert_eq!(
        oct_decode(v[INTENSITY], v[INTENSITY + 1]).map(f32::round),
        [0.0, 0.0, 1.0]
    );

    let plain = points(&Points {
        normals: Vec::new(),
        ..tile
    });

    assert_eq!(plain[RETURNS], 0);
}

#[test]
fn half_floats_round_to_nearest() {
    assert_eq!(super::half(1.0), 0x3c00);
    assert_eq!(super::half(-2.0), 0xc000);
    assert_eq!(super::half(65504.0), 0x7bff);
    assert_eq!(super::half(1e6), 0x7c00);
    assert_eq!(super::half(5.960_464_5e-8), 0x0001);
    assert_eq!(super::half(1e-9), 0);
    assert_eq!(super::half(0.333_333_34), 0x3555);
}

#[test]
fn splats_farthest_first_along_the_view() {
    let centers = [[0.0, 0.0, 1.0], [0.0, 0.0, 5.0], [0.0, 0.0, -2.0], [0.0, 3.0, 5.0]];
    let (mut order, mut sorting) = (Vec::new(), super::SplatSorting::default());

    // Looking down z: the largest z farthest
    super::sort_splats(&centers, [0.0, 0.0, 1.0], &mut order, &mut sorting);
    assert_eq!(order, [1, 3, 0, 2]);

    // The other way
    super::sort_splats(&centers, [0.0, 0.0, -1.0], &mut order, &mut sorting);
    assert_eq!(order, [2, 0, 1, 3]);
}
