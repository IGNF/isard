//! The vertices of a tile's points and splats as the GPU takes them, made by the engines (a tile decoded on the main
//! thread) and by the decoding module (in the workers): its points as a point cloud's (`lidar::points`), their RGB,
//! their normal oct-encoded in the intensity (flagged in the returns); its splats' (`SPLAT_STRIDE`). Its primitives'
//! vertices are the graphic engine's (`isard_graphic_engine::renderer::meshes::vertices`)

use isard_graphic_engine::formats::gltf::{Points, Splats};
use lidar::points::{Attributes, STRIDE, push};

/// The vertices of a tile's points (`STRIDE` bytes each)
#[must_use]
pub fn points(points: &Points) -> Vec<u8> {
    let mut out = Vec::with_capacity(points.colors.len() * STRIDE);

    for (i, (position, color)) in points
        .positions
        .as_chunks::<3>()
        .0
        .iter()
        .zip(&points.colors)
        .enumerate()
    {
        let normal = points.normals.get(i).map(|&n| oct_encode(n));
        let attributes = Attributes {
            rgb: [color[0], color[1], color[2]],
            class: 0,
            intensity: normal.map_or(0, u16::from_le_bytes),
            returns: [u8::from(normal.is_some()), 0],
        };

        push(&mut out, *position, &attributes);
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

/// Bytes of a splat as the GPU takes them: x, y, z (f32) around the anchor, its RGBA, then its covariance's six values
/// as half floats (xx, xy | xz, yy | yz, zz), four bytes left: two texels of four u32
pub const SPLAT_STRIDE: usize = 32;

/// The vertices of a tile's splats (`SPLAT_STRIDE` bytes each)
#[must_use]
pub fn splats(splats: &Splats) -> Vec<u8> {
    let mut out = Vec::with_capacity(splats.colors.len() * SPLAT_STRIDE);

    for ((position, color), covariance) in splats
        .positions
        .as_chunks::<3>()
        .0
        .iter()
        .zip(&splats.colors)
        .zip(&splats.covariances)
    {
        for coordinate in position {
            out.extend_from_slice(&coordinate.to_le_bytes());
        }

        out.extend_from_slice(color);

        for pair in covariance.as_chunks::<2>().0 {
            out.extend_from_slice(&half(pair[0]).to_le_bytes());
            out.extend_from_slice(&half(pair[1]).to_le_bytes());
        }

        out.extend_from_slice(&[0; 4]);
    }

    out
}

/// The bits of a half float nearest `v` (rounded to nearest even, subnormals kept, infinite past 65504)
#[must_use]
pub fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32;
    let mantissa = bits & 0x7f_ffff;

    if exponent == 0xff {
        return sign | 0x7c00 | if mantissa == 0 { 0 } else { 0x200 };
    }

    let e = exponent - 127 + 15;

    if e >= 0x1f {
        return sign | 0x7c00;
    }
    if e <= 0 {
        if e < -10 {
            return sign;
        }

        // Subnormal: the implicit bit made explicit, shifted down
        let m = mantissa | 0x80_0000;
        let shift = (14 - e) as u32;
        let rounded = (m + (1 << (shift - 1)) - 1 + ((m >> shift) & 1)) >> shift;

        return sign | rounded as u16;
    }

    let rounded = mantissa + 0xfff + ((mantissa >> 13) & 1);

    if rounded & 0x80_0000 != 0 {
        return sign | (((e + 1) as u16) << 10);
    }

    sign | ((e as u16) << 10) | (rounded >> 13) as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::oct_decode;
    use lidar::points::{COLOR, INTENSITY, RETURNS};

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
}
