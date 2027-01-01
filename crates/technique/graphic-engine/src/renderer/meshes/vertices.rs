//! The vertices of a decoded mesh as the GPU takes them (`material`'s layouts), made where the mesh is uploaded
//! (`UploadedMesh`) and by the decoding modules in the workers: a primitive's x, y, z, u, v in f32 (`interleaved`)
//! or quantized in a box (`Quantization`), its indices in 16 bits where they fit
//! (`short_indices`), its morph targets' offsets (`morph_offsets`), its skin (`skin`); the points' (`points`).

pub mod points;

use crate::formats::gltf::{MorphTargets, Primitive};

/// A primitive's indices in 16 bits where its `vertices` all fit in them (65,536 at most, a photomesh's every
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

#[cfg(test)]
mod tests {
    use super::*;

    fn primitive(positions: Vec<f32>, uvs: Vec<f32>) -> Primitive {
        Primitive {
            positions,
            uvs: uvs.into(),
            indices: Vec::new().into(),
            image: None,
            wrap: Default::default(),
            color: [1.0; 4],
            features: None,
            skin: None,
            morph: None,
        }
    }

    /// A vertex back from its words, as `tiles3d.wgsl` reads it
    fn back(q: &Quantization, words: &[u32]) -> [f32; 5] {
        let &[a, b, c] = words else { unreachable!() };
        let x = a & POSITION_MAX;
        let y = (a >> POSITION_BITS) | ((b << (32 - POSITION_BITS)) & POSITION_MAX);
        let z = b >> (2 * POSITION_BITS - 32);
        let [u, v] = [c & 0xffff, c >> 16].map(|n| n as f32 / f32::from(u16::MAX));

        [
            q.min[0] + x as f32 * q.step[0],
            q.min[1] + y as f32 * q.step[1],
            q.min[2] + z as f32 * q.step[2],
            q.uv_min[0] + u * q.uv_range[0],
            q.uv_min[1] + v * q.uv_range[1],
        ]
    }

    #[test]
    fn a_tile_of_ten_kilometres_back_within_five_millimetres() {
        let a = primitive(vec![-5000.0, 12.5, -40.0, 4999.0, 3.25, 60.0], vec![0.0, 1.0, 1.0, 0.0]);
        let b = primitive(
            vec![1234.567, -4321.0, 0.004, 5000.0, 5000.0, -59.9],
            vec![0.25, 0.75, 2.0, -1.0],
        );
        let q = Quantization::of([&a, &b]);

        for p in [&a, &b] {
            let words = q.quantized(p);

            assert_eq!(words.len() * 4, p.positions.len() / 3 * QUANTIZED_STRIDE);
            for (i, vertex) in words.as_chunks::<3>().0.iter().enumerate() {
                let got = back(&q, vertex);

                for k in 0..3 {
                    assert!((got[k] - p.positions[i * 3 + k]).abs() < 0.005, "{got:?} {k}");
                }
                for k in 0..2 {
                    assert!(
                        (got[3 + k] - p.uvs[i * 2 + k]).abs() < 3.0 / 65_535.0 * 3.0,
                        "{got:?} {k}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_flat_tile_and_its_array_back() {
        let flat = primitive(vec![1.0, 2.0, 3.0, 4.0, 2.0, 3.0], vec![0.5, 0.5, 0.5, 0.5]);
        let q = Quantization::of([&flat]);

        assert_eq!(q.step[1], 1.0);
        assert_eq!(q.uv_range, [1.0, 1.0]);
        assert_eq!(Quantization::from_slice(&q.to_array()), Some(q));
        assert_eq!(Quantization::from_slice(&[0.0; 9]), None);
        assert_eq!(back(&q, &q.quantized(&flat)[3..]), [4.0, 2.0, 3.0, 0.5, 0.5]);
    }

    #[test]
    fn indices_are_short_while_the_vertices_fit() {
        assert_eq!(short_indices(&[0, 65_535, 7], 65_536), Some(vec![0, 65_535, 7]));
        assert_eq!(short_indices(&[0, 65_536], 65_537), None);
    }
}
