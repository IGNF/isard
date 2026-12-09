//! Gaussian splats on the GPU: their vertices in a table, two `Rgba32Uint` texels a splat (`STRIDE` bytes): x, y, z
//! (f32) around the anchor, the RGBA, then the covariance's six values as half floats (xx, xy | xz, yy | yz, zz), four
//! bytes left. Sorting and projecting them come here as they are ported (`docs/contribute/target.md`).

use crate::formats::gltf::Splats;

/// Bytes of a splat's vertex
pub const STRIDE: usize = 32;

/// The vertices of decoded splats (`STRIDE` bytes each)
#[must_use]
pub fn vertices(splats: &Splats) -> Vec<u8> {
    let mut out = Vec::with_capacity(splats.colors.len() * STRIDE);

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

    #[test]
    fn half_floats_round_to_nearest() {
        assert_eq!(half(1.0), 0x3c00);
        assert_eq!(half(-2.0), 0xc000);
        assert_eq!(half(65504.0), 0x7bff);
        assert_eq!(half(1e6), 0x7c00);
        assert_eq!(half(5.960_464_5e-8), 0x0001);
        assert_eq!(half(1e-9), 0);
        assert_eq!(half(0.333_333_34), 0x3555);
    }

    #[test]
    fn a_splat_is_two_texels() {
        let splats = Splats {
            positions: vec![1.0, 2.0, 3.0],
            covariances: vec![[1.0, 0.0, 0.0, 1.0, 0.0, 1.0]],
            colors: vec![[10, 20, 30, 40]],
        };
        let v = vertices(&splats);

        assert_eq!(v.len(), STRIDE);
        assert_eq!(&v[12..16], &[10, 20, 30, 40]);
        assert_eq!(&v[16..18], &half(1.0).to_le_bytes());
        assert_eq!(&v[28..], &[0; 4]);
    }
}
