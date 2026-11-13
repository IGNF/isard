//! The vertices of a tile as the GPU takes them, made by the engines (a tile decoded on the main thread) and by the
//! decoding module (in the workers): a primitive's x, y, z, u, v; its points as a point cloud's (`pointcloud::points`),
//! their RGB, their normal oct-encoded in the intensity (flagged in the returns); its splats' (`SPLAT_STRIDE`)

use crate::decode::{MorphTargets, Points, Primitive, Splats};
use pointcloud::points::{Attributes, STRIDE, push};

/// A primitive's indices in 16 bits where its `vertices` all fit in them (fewer than 65,536, a photomesh's every
/// tile): half their memory, on the GPU as on their way from the workers. None past them
#[must_use]
pub fn short_indices(indices: &[u32], vertices: usize) -> Option<Vec<u16>> {
    (vertices <= usize::from(u16::MAX) + 1).then(|| indices.iter().map(|&i| i as u16).collect())
}

/// The vertices of a primitive: x, y, z, u, v
#[must_use]
pub fn interleaved(primitive: &Primitive) -> Vec<f32> {
    primitive
        .positions
        .as_chunks::<3>()
        .0
        .iter()
        .zip(primitive.uvs.as_chunks::<2>().0)
        .flat_map(|(&[x, y, z], &[u, v])| [x, y, z, u, v])
        .collect()
}

/// The offsets of a primitive's morph targets, target after target, `numbers` (its positions' x, y, z) each: a target
/// without positions zeros
#[must_use]
pub fn morph_offsets(numbers: usize, morph: &MorphTargets) -> Vec<f32> {
    morph
        .offsets
        .iter()
        .flat_map(|offsets| {
            if offsets.len() == numbers {
                offsets.clone()
            } else {
                vec![0.0; numbers]
            }
        })
        .collect()
}

/// The skin of a primitive's vertices for the GPU (`SKIN_STRIDE` bytes each): its palette entries (u16) and their
/// weights (unorm16), then its feature (f32, 0 without); None without a skin
#[must_use]
pub fn skin(primitive: &Primitive) -> Option<Vec<u8>> {
    let skin = primitive.skin.as_ref()?;
    let feature = |i: usize| {
        primitive
            .features
            .as_ref()
            .and_then(|features| features.get(i))
            .copied()
            .unwrap_or(0.0)
    };
    let mut out = Vec::with_capacity(skin.len() * SKIN_STRIDE);

    for (i, (joints, weights)) in skin.iter().enumerate() {
        for value in joints.iter().chain(weights) {
            out.extend_from_slice(&value.to_le_bytes());
        }

        out.extend_from_slice(&feature(i).to_le_bytes());
    }

    Some(out)
}

/// Bytes of a vertex's skin (`skin`)
pub const SKIN_STRIDE: usize = 20;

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

/// Bins of the counting sort at most: 16 bits of depth
const MAX_BINS: usize = 1 << 16;

/// What `sort_splats` works in, kept from one sort to the next: each splat's bin, the bins' counts
#[derive(Default)]
pub struct SplatSorting {
    keys: Vec<u32>,
    counts: Vec<u32>,
}

/// The order of splats (`centers`) along the view's `direction`, farthest first, into `order`: a counting sort of
/// their depth on as many bins as splats (16 bits at most), linear in their count
pub fn sort_splats(centers: &[[f32; 3]], direction: [f32; 3], order: &mut Vec<u32>, sorting: &mut SplatSorting) {
    let bins = centers.len().next_power_of_two().clamp(256, MAX_BINS);
    let SplatSorting { keys, counts } = sorting;

    // Farthest first: the deepest in the lowest bin
    keys.clear();
    keys.extend(
        centers
            .iter()
            .map(|c| (-(c[0] * direction[0] + c[1] * direction[1] + c[2] * direction[2])).to_bits()),
    );

    let depths = || keys.iter().map(|&k| f32::from_bits(k));
    let (min, max) = depths().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), d| (lo.min(d), hi.max(d)));
    let scale = if max > min {
        (bins - 1) as f32 / (max - min)
    } else {
        0.0
    };

    // Each depth into its bin
    for key in keys.iter_mut() {
        *key = ((f32::from_bits(*key) - min) * scale) as u32;
    }

    // The splats of each bin counted, then summed: where each bin starts in `order`
    counts.clear();
    counts.resize(bins + 1, 0);

    for &key in keys.iter() {
        counts[key as usize + 1] += 1;
    }

    for bin in 1..=bins {
        counts[bin] += counts[bin - 1];
    }

    // Each splat at the next slot of its bin
    order.clear();
    order.resize(centers.len(), 0);

    for (i, &key) in keys.iter().enumerate() {
        let slot = &mut counts[key as usize];

        order[*slot as usize] = i as u32;
        *slot += 1;
    }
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
}

#[cfg(test)]
mod short_tests {
    use super::short_indices;

    #[test]
    fn indices_are_short_while_the_vertices_fit() {
        assert_eq!(short_indices(&[0, 65_535, 7], 65_536), Some(vec![0, 65_535, 7]));
        assert_eq!(short_indices(&[0, 65_536], 65_537), None);
    }
}
