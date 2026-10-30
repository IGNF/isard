//! The vertices of a tile as the GPU takes them, made by the engines (a tile decoded on the main thread) and by the
//! decoding module (in the workers): a primitive's x, y, z, u, v; its points as a point cloud's (`pointcloud::points`),
//! their RGB, their normal oct-encoded in the intensity (flagged in the returns)

use crate::decode::{Points, Primitive};
use pointcloud::points::{Attributes, STRIDE, push};

/// The vertices of a primitive: x, y, z, u, v
#[must_use]
pub fn interleaved(p: &Primitive) -> Vec<f32> {
    p.positions
        .as_chunks::<3>()
        .0
        .iter()
        .zip(p.uvs.as_chunks::<2>().0)
        .flat_map(|(&[x, y, z], &[u, v])| [x, y, z, u, v])
        .collect()
}

/// The vertices of a tile's points (`STRIDE` bytes each)
#[must_use]
pub fn points(points: &Points) -> Vec<u8> {
    let mut out = Vec::with_capacity(points.colors.len() * STRIDE);

    for (i, (p, c)) in points
        .positions
        .as_chunks::<3>()
        .0
        .iter()
        .zip(&points.colors)
        .enumerate()
    {
        let normal = points.normals.get(i).map(|&n| oct_encode(n));
        let attributes = Attributes {
            rgb: [c[0], c[1], c[2]],
            class: 0,
            intensity: normal.map_or(0, u16::from_le_bytes),
            returns: [u8::from(normal.is_some()), 0],
        };

        push(&mut out, *p, &attributes);
    }

    out
}

/// Two bytes of a unit normal, oct-encoded (the inverse of `decode::oct_decode`)
#[must_use]
pub fn oct_encode(n: [f32; 3]) -> [u8; 2] {
    let l1 = n[0].abs() + n[1].abs() + n[2].abs();

    if l1 <= 0.0 {
        return [128, 128];
    }

    let (mut x, mut y) = (n[0] / l1, n[1] / l1);

    if n[2] < 0.0 {
        (x, y) = ((1.0 - y.abs()) * x.signum(), (1.0 - x.abs()) * y.signum());
    }

    let byte = |v: f32| ((v * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;

    [byte(x), byte(y)]
}

#[cfg(test)]
mod tests {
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
}
