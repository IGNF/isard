//! Gaussian splats of a glTF (`KHR_gaussian_splatting`): from their accessors, or from an SPZ stream
//! (`KHR_gaussian_splatting_compression_spz_2`, gzip-compressed: the caller inflates it beforehand). Each splat comes
//! out as its center, its 3D covariance in world axes (the node transforms applied: Σ = M R S Sᵀ Rᵀ Mᵀ) and its color
//! of degree 0 with its opacity; the higher degrees of its spherical harmonics are left out.

use super::{Gltf, MAX_VALUES, Splats, index, srgb_encoded};
use glam::{DMat4, DVec3, Mat3, Quat, Vec3};
use serde_json::Value;

/// The extension of the splats' primitives
pub const EXTENSION: &str = "KHR_gaussian_splatting";
/// Their SPZ compression
pub const SPZ: &str = "KHR_gaussian_splatting_compression_spz_2";

/// The spherical harmonic of degree 0, `1 / (2√π)`: a splat's color is `0.5 + SH_C0 · its coefficient`
pub const SH_C0: f32 = 0.282_094_8;
/// Values a splat counts against the file's budget (`Gltf::spend`): its center, rotation, scale, color and opacity
const VALUES_PER_SPLAT: usize = 14;
/// Bytes of an SPZ stream's header
const SPZ_HEADER: usize = 16;
/// Bytes a splat takes in an SPZ stream before the harmonics, at most: its position, opacity, color, scales, and its
/// rotation of version 3
const SPZ_BYTES_PER_SPLAT: usize = 9 + 1 + 3 + 3 + 4;
/// Bytes of an SPZ stream worth inflating: the splats a glTF may hold (`MAX_VALUES`), the harmonics after them unread
pub const MAX_SPZ_BYTES: usize = SPZ_HEADER + MAX_VALUES / VALUES_PER_SPLAT * SPZ_BYTES_PER_SPLAT;
/// SPZ's quantization of the colors (its `colorScale`)
const SPZ_COLOR_SCALE: f32 = 0.15;
/// The magic of an SPZ header, "NGSP"
const SPZ_MAGIC: u32 = 0x5053_474e;

/// Splats as stored, before the node transforms: centers, unit quaternions (x, y, z, w), linear scales, colors of
/// degree 0 (0-1, display) and opacities (0-1)
#[derive(Default)]
pub struct Stored {
    /// In the scene's axes
    pub centers: Vec<[f32; 3]>,
    /// Unit quaternions: x, y, z, w
    pub rotations: Vec<[f32; 4]>,
    /// Linear, along the splat's axes
    pub scales: Vec<[f32; 3]>,
    /// Of degree 0, 0 to 1 (display)
    pub colors: Vec<[f32; 3]>,
    /// 0 to 1
    pub opacities: Vec<f32>,
}

impl Stored {
    fn len(&self) -> usize {
        self.centers.len()
    }

    /// The splats in world axes: centers through `world`, covariances by its linear part
    #[must_use]
    pub fn to_world(&self, world: &DMat4) -> (Splats, Vec<DVec3>) {
        // In f32: the covariances go to the GPU in half floats
        let m = Mat3::from_mat4(world.as_mat4());
        let mut out = Splats {
            positions: Vec::new(),
            covariances: Vec::with_capacity(self.len()),
            colors: Vec::with_capacity(self.len()),
        };
        let centers = self
            .centers
            .iter()
            .map(|&c| world.transform_point3(DVec3::from(c.map(f64::from))))
            .collect();

        for k in 0..self.len() {
            let r = Mat3::from_quat(Quat::from_array(self.rotations[k]).normalize());
            let t = m * r * Mat3::from_diagonal(Vec3::from(self.scales[k]));
            let sigma = t * t.transpose();

            out.covariances.push([
                sigma.x_axis.x,
                sigma.y_axis.x,
                sigma.z_axis.x,
                sigma.y_axis.y,
                sigma.z_axis.y,
                sigma.z_axis.z,
            ]);

            let [r, g, b] = self.colors[k];
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;

            out.colors.push([byte(r), byte(g), byte(b), byte(self.opacities[k])]);
        }

        (out, centers)
    }
}

/// The splats of a primitive from its accessors: `POSITION`, the extension's `ROTATION`, `SCALE`, `OPACITY` and
/// `SH_DEGREE_0_COEF_0` (else `COLOR_0`, the fallback)
pub(super) fn from_accessors(gltf: &Gltf, primitive: &Value) -> Result<Option<Stored>, String> {
    let attributes = &primitive["attributes"];
    let attribute = |name: &str| index(&attributes[name]);
    let Some(position) = attribute("POSITION") else {
        return Ok(None);
    };
    let floats = |a: usize| gltf.floats(a);
    let positions = floats(position)?;
    let count = positions.len() / 3;
    let rotations = floats(attribute("KHR_gaussian_splatting:ROTATION").ok_or("splats without ROTATION")?)?;
    let scales = floats(attribute("KHR_gaussian_splatting:SCALE").ok_or("splats without SCALE")?)?;
    let opacities = match attribute("KHR_gaussian_splatting:OPACITY") {
        Some(a) => floats(a)?.to_vec(),
        None => Vec::new(),
    };
    let (colors, from_sh) = match attribute("KHR_gaussian_splatting:SH_DEGREE_0_COEF_0") {
        Some(a) => (floats(a)?, true),
        None => (floats(attribute("COLOR_0").ok_or("splats without color")?)?, false),
    };
    let width = if colors.len() == count * 4 { 4 } else { 3 };

    gltf.spend(count.saturating_mul(VALUES_PER_SPLAT))?;
    if rotations.len() != count * 4
        || scales.len() != count * 3
        || colors.len() != count * width
        || !(opacities.is_empty() && width == 4 || opacities.len() == count)
    {
        return Err("inconsistent glTF splats".into());
    }

    // The extension's `colorSpace`: the harmonics' colors sRGB-encoded, or linear
    let linear = primitive["extensions"][EXTENSION]["colorSpace"].as_str() == Some("lin_rec709_display");
    let color = |v: f32| match (from_sh, 0.5 + v * SH_C0) {
        (false, _) => v,
        (true, color) if linear => srgb_encoded(f64::from(color)) as f32,
        (true, color) => color,
    };

    Ok(Some(Stored {
        centers: positions.as_chunks::<3>().0.to_vec(),
        rotations: rotations.as_chunks::<4>().0.to_vec(),
        scales: scales.as_chunks::<3>().0.to_vec(),
        colors: colors
            .chunks_exact(width)
            .map(|c| [color(c[0]), color(c[1]), color(c[2])])
            .collect(),
        opacities: if opacities.is_empty() {
            colors.as_chunks::<4>().0.iter().map(|c| c[3]).collect()
        } else {
            opacities
        },
    }))
}

/// Splats from an inflated SPZ stream (versions 2 and 3): a 16-byte header (magic, version, count, degree of the
/// spherical harmonics, fractional bits of the positions, flags), then the positions (24-bit fixed point), opacities,
/// colors, log scales, rotations (x, y, z of 8 bits in version 2; the smallest three of 10 bits in version 3) and the
/// harmonics, left out
pub(super) fn from_spz(bytes: &[u8], gltf: &Gltf) -> Result<Stored, String> {
    let header = bytes.get(..SPZ_HEADER).ok_or("SPZ header truncated")?;
    let word = |i: usize| u32::from_le_bytes([header[i], header[i + 1], header[i + 2], header[i + 3]]);
    let (magic, version, count) = (word(0), word(4), word(8) as usize);
    let fractional = header[13];

    if magic != SPZ_MAGIC || !(2..=3).contains(&version) {
        return Err("SPZ version unsupported (2 and 3 only)".into());
    }

    let rotation_bytes = if version == 3 { 4 } else { 3 };
    // Positions, opacity, color, scales, rotation (the harmonics after them unread)
    let per_splat = 9 + 1 + 3 + 3 + rotation_bytes;
    let size = count.checked_mul(per_splat).ok_or("SPZ too large")?;

    gltf.spend(count.saturating_mul(VALUES_PER_SPLAT))?;

    let body = bytes.get(SPZ_HEADER..SPZ_HEADER + size).ok_or("SPZ truncated")?;

    let (positions, rest) = body.split_at(count * 9);
    let (alphas, rest) = rest.split_at(count);
    let (colors, rest) = rest.split_at(count * 3);
    let (scales, rotations) = rest.split_at(count * 3);
    let unit = 1.0 / (1u32 << fractional.min(24)) as f32;
    let fixed = |b: &[u8]| (i32::from_le_bytes([b[0], b[1], b[2], 0]) << 8 >> 8) as f32 * unit;
    let color = |c: u8| (f32::from(c) / 255.0 - 0.5) / SPZ_COLOR_SCALE * SH_C0 + 0.5;
    let scale = |s: u8| (f32::from(s) / 16.0 - 10.0).exp();

    Ok(Stored {
        centers: positions
            .as_chunks::<9>()
            .0
            .iter()
            .map(|p| [fixed(&p[0..3]), fixed(&p[3..6]), fixed(&p[6..9])])
            .collect(),
        rotations: rotations
            .chunks_exact(rotation_bytes)
            .map(|r| {
                if version == 3 {
                    smallest_three(r)
                } else {
                    first_three(r)
                }
            })
            .collect(),
        scales: scales
            .as_chunks::<3>()
            .0
            .iter()
            .map(|s| [scale(s[0]), scale(s[1]), scale(s[2])])
            .collect(),
        colors: colors
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| [color(c[0]), color(c[1]), color(c[2])])
            .collect(),
        opacities: alphas.iter().map(|&a| f32::from(a) / 255.0).collect(),
    })
}

/// A quaternion of SPZ 2: x, y, z of 8 bits, w positive and of unit length
fn first_three(r: &[u8]) -> [f32; 4] {
    let [x, y, z] = [r[0], r[1], r[2]].map(|b| f32::from(b) / 127.5 - 1.0);

    [x, y, z, (1.0 - x * x - y * y - z * z).max(0.0).sqrt()]
}

/// A quaternion of SPZ 3: its largest component left out (its index in the top 2 bits), the three others of 10 bits
/// each (a sign, 9 bits of magnitude up to 1/√2), the last in the lowest bits
fn smallest_three(r: &[u8]) -> [f32; 4] {
    const MASK: u32 = (1 << 9) - 1;

    let mut bits = u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
    let largest = (bits >> 30) as usize;
    let mut q = [0.0f32; 4];

    for i in (0..4).rev().filter(|&i| i != largest) {
        let magnitude = std::f32::consts::FRAC_1_SQRT_2 * (bits & MASK) as f32 / MASK as f32;

        q[i] = if bits >> 9 & 1 == 1 { -magnitude } else { magnitude };
        bits >>= 10;
    }
    q[largest] = (1.0 - q.iter().map(|v| v * v).sum::<f32>()).max(0.0).sqrt();

    q
}

/// The buffer view of a primitive's SPZ stream, None without
pub(super) fn spz_view(primitive: &Value) -> Option<usize> {
    index(&primitive["extensions"][EXTENSION]["extensions"][SPZ]["bufferView"])
}

#[cfg(test)]
mod tests {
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
}
