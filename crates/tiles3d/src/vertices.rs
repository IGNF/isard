//! The vertices of a tile as the GPU takes them, made by the engines (a tile decoded on the main thread) and by the
//! decoding module (in the workers): a primitive's x, y, z, u, v (a tile's quantized: `Quantization`); its points as a point cloud's (`pointcloud::points`),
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

/// Bits of a quantized position along each axis (`Quantization`): two words a position, 21 bits an axis
pub const POSITION_BITS: u32 = 21;
/// The largest quantized coordinate along an axis
const POSITION_MAX: u32 = (1 << POSITION_BITS) - 1;
/// Bytes of a quantized vertex (`quantized`): its position in two words, its texture coordinates in two unorm16
pub const QUANTIZED_STRIDE: usize = 12;

/// The box a tile's primitives' positions are quantized in and the range of their texture coordinates, the same for
/// every primitive of the tile (its uniforms): a vertex 12 bytes on the GPU in place of 20 (x, y, z, u, v in f32).
/// 21 bits an axis: a box of 10 km in steps of 5 mm, finer than the geometric error of any tile that wide; texture
/// coordinates in 16 bits over their range, a 65,536th of it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quantization {
    /// The box's lowest corner, around the anchor (metres)
    pub min: [f32; 3],
    /// A quantized step along each axis (metres)
    pub step: [f32; 3],
    /// The lowest texture coordinates
    pub uv_min: [f32; 2],
    /// Their range (unorm16 1 at its end)
    pub uv_range: [f32; 2],
}

impl Quantization {
    /// The box and range of `primitives`' vertices (finite ones; a degenerate axis a step of 1)
    #[must_use]
    pub fn of<'a>(primitives: impl IntoIterator<Item = &'a Primitive>) -> Self {
        let (mut low, mut high) = ([f32::INFINITY; 5], [f32::NEG_INFINITY; 5]);

        for primitive in primitives {
            for (position, uv) in primitive
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .zip(primitive.uvs.as_chunks::<2>().0)
            {
                for (k, value) in position.iter().chain(uv).enumerate() {
                    if value.is_finite() {
                        low[k] = low[k].min(*value);
                        high[k] = high[k].max(*value);
                    }
                }
            }
        }

        let span = |k: usize| {
            let span = high[k] - low[k];

            if span.is_finite() && span > 0.0 { span } else { 0.0 }
        };
        let start = |k: usize| if low[k].is_finite() { low[k] } else { 0.0 };
        let step = |k: usize| match span(k) {
            0.0 => 1.0,
            span => span / POSITION_MAX as f32,
        };
        let range = |k: usize| match span(k) {
            0.0 => 1.0,
            span => span,
        };

        Self {
            min: [start(0), start(1), start(2)],
            step: [step(0), step(1), step(2)],
            uv_min: [start(3), start(4)],
            uv_range: [range(3), range(4)],
        }
    }

    /// As the GPU takes it (`tiles3d.wgsl`'s `Tile::quantized`) and the workers send it: min x, y, z, then the steps,
    /// then the texture coordinates' min and range
    #[must_use]
    pub fn to_array(&self) -> [f32; 10] {
        let [x, y, z] = self.min;
        let [sx, sy, sz] = self.step;
        let [u, v] = self.uv_min;
        let [ru, rv] = self.uv_range;

        [x, y, z, sx, sy, sz, u, v, ru, rv]
    }

    /// From `to_array`'s numbers; None for fewer
    #[must_use]
    pub fn from_slice(numbers: &[f32]) -> Option<Self> {
        let &[x, y, z, sx, sy, sz, u, v, ru, rv] = numbers.get(..10)?.as_array()?;

        Some(Self {
            min: [x, y, z],
            step: [sx, sy, sz],
            uv_min: [u, v],
            uv_range: [ru, rv],
        })
    }

    /// A primitive's vertices, three words each: x and the low 11 bits of y, the high 10 bits of y and z, then u and
    /// v in unorm16 (u in the low half: the GPU's `Unorm16x2` reads it first)
    #[must_use]
    pub fn quantized(&self, primitive: &Primitive) -> Vec<u32> {
        let along =
            |value: f32, min: f32, step: f32| ((value - min) / step).round().clamp(0.0, POSITION_MAX as f32) as u32;
        let unorm = |value: f32, min: f32, range: f32| {
            ((value - min) / range * f32::from(u16::MAX))
                .round()
                .clamp(0.0, f32::from(u16::MAX)) as u32
        };

        primitive
            .positions
            .as_chunks::<3>()
            .0
            .iter()
            .zip(primitive.uvs.as_chunks::<2>().0)
            .flat_map(|(&[x, y, z], &[u, v])| {
                let [qx, qy, qz] = [(x, 0), (y, 1), (z, 2)].map(|(c, k)| along(c, self.min[k], self.step[k]));

                [
                    qx | (qy << POSITION_BITS),
                    (qy >> (32 - POSITION_BITS)) | (qz << (2 * POSITION_BITS - 32)),
                    unorm(u, self.uv_min[0], self.uv_range[0]) | (unorm(v, self.uv_min[1], self.uv_range[1]) << 16),
                ]
            })
            .collect()
    }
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
mod quantized_tests;
#[cfg(test)]
mod short_tests;
#[cfg(test)]
mod tests;
