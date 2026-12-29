//! Domain · lidar — what the readers of a cloud's JSON metadata (EPT, Potree) share: its lists of numbers, its octree's
//! cube.

use serde_json::Value;

/// The numbers of a JSON array of `N` finite numbers
pub(super) fn numbers<const N: usize>(value: &Value) -> Option<[f64; N]> {
    let list = value.as_array().filter(|a| a.len() == N)?;
    let mut out = [0.0; N];

    for (o, v) in out.iter_mut().zip(list) {
        *o = v.as_f64().filter(|v| v.is_finite())?;
    }

    Some(out)
}

/// The side of the cube from corner `min` to corner `max`; None when they are not a cube's (to a millionth of the side,
/// the rounding of a file's decimals)
pub(super) fn cube_side(min: [f64; 3], max: [f64; 3]) -> Option<f64> {
    let side = max[0] - min[0];
    let cube = side > 0.0 && (0..3).all(|i| ((max[i] - min[i]) - side).abs() <= side * 1e-6);

    cube.then_some(side)
}
