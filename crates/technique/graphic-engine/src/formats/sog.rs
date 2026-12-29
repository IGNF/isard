//! Gaussian splats in a SOG file (`PlayCanvas`'s Spatially Ordered Gaussians, versions 2 and 3): a zip, its entries
//! stored or deflated, of a `meta.json` and lossless WebP images. Each splat is one pixel of every image, in rows: the
//! low and high bytes of its center, its rotation, its scales and its color as indices into codebooks, its opacity in
//! the color's alpha. The two versions differ by how a rotation and an opacity are written (`Version`).
//!
//! The higher degrees of the spherical harmonics (`shN`) are left out, as for the other splats, and so are the data an
//! application adds to version 3 (`blind`, `extras`). `tests/sog.rs` compares what is read with `PlayCanvas`'s reader.

use crate::formats::gltf::splats::{SH_C0, Stored};
use serde_json::Value;
use std::borrow::Cow;

/// More splats than this: not a file to draw in one piece
const MAX_SPLATS: usize = 32 << 20;

/// The number of entries of a codebook: an index is a byte
const CODEBOOK_LENGTH: usize = 256;

/// The version of a SOG file, which says how its rotations and opacities are written
#[derive(Clone, Copy)]
enum Version {
    Two,
    Three,
}

impl Version {
    /// The version `meta.json` gives
    fn of(meta: &Value) -> Result<Self, String> {
        match meta["version"].as_u64() {
            Some(2) => Ok(Self::Two),
            Some(3) => Ok(Self::Three),
            _ => Err("SOG: neither version 2 nor version 3".to_owned()),
        }
    }

    /// The rotation (x, y, z, w) a pixel of `quats.webp` holds
    fn rotation(self, pixel: [u8; 4]) -> [f32; 4] {
        match self {
            Self::Two => rotation_from_smallest_three(pixel),
            Self::Three => rotation_from_exponential_map(pixel),
        }
    }

    /// The opacity (0 to 1) the alpha of `sh0.webp` holds
    fn opacity(self, alpha: u8) -> f32 {
        match self {
            Self::Two => f32::from(alpha) / 255.0,
            // Version 3 writes the square root of the opacity, 204 for an opacity of 1. More than 204 is a splat merged
            // from several, up to 1.5625: PlayCanvas draws it with a wider opaque middle, isard as an opacity of 1
            Self::Three => (f32::from(alpha) / 204.0).powi(2).min(1.0),
        }
    }
}

/// A rotation of version 2: the three smallest components among w, x, y, z, in this order, each from -1/√2 to 1/√2. The
/// alpha says which one is left out (252 for w to 255 for z; a smaller value is reserved, and read as 252)
fn rotation_from_smallest_three([a, b, c, alpha]: [u8; 4]) -> [f32; 4] {
    let [a, b, c] = [a, b, c].map(|byte| (f32::from(byte) / 255.0 - 0.5) * std::f32::consts::SQRT_2);
    let largest = (1.0 - (a * a + b * b + c * c)).max(0.0).sqrt();

    match alpha {
        253 => [largest, b, c, a],
        254 => [b, largest, c, a],
        255 => [b, c, largest, a],
        _ => [a, b, c, largest],
    }
}

/// A rotation of version 3: its axis, as long as its angle over half a turn (the exponential map). A component is a
/// byte from -1 to 1 whose zero is 128, so that no rotation is written exactly
fn rotation_from_exponential_map([x, y, z, _]: [u8; 4]) -> [f32; 4] {
    let [x, y, z] = [x, y, z].map(|byte| (f32::from(byte) - 128.0) / 127.0);
    let length = (x * x + y * y + z * z).sqrt();

    if length == 0.0 {
        return [0.0, 0.0, 0.0, 1.0];
    }

    let half_angle = length * std::f32::consts::FRAC_PI_2;
    let along = half_angle.sin() / length;

    [x * along, y * along, z * along, half_angle.cos()]
}

/// A lossless WebP's RGBA pixels, at least `count` of them
fn pixels(webp: &[u8], count: usize) -> Result<Vec<u8>, String> {
    let mut decoder =
        image_webp::WebPDecoder::new(std::io::Cursor::new(webp)).map_err(|e| format!("SOG: WebP: {e}"))?;
    let (width, height) = decoder.dimensions();
    let size = width as usize * height as usize;

    if size < count {
        return Err("SOG: an image smaller than its splats".to_owned());
    }
    // Its pixels allocated: not many more than its splats (a square of them, rounded up)
    if size > count.saturating_mul(2).saturating_add(1 << 16) {
        return Err("SOG: an image larger than its splats".to_owned());
    }

    let mut out = vec![0; decoder.output_buffer_size().ok_or("SOG: WebP too large")?];

    decoder.read_image(&mut out).map_err(|e| format!("SOG: WebP: {e}"))?;

    // Opaque images come as RGB
    if !decoder.has_alpha() {
        out = out
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect();
    }

    Ok(out)
}

/// A codebook of the metadata: the 256 values the bytes of an image stand for.
///
/// Older converters wrote null for the first value; it is rebuilt one step before the second, a step being the mean one
/// of the codebook, as `PlayCanvas` does (`_patchCodebooks`, `gsplat-sog-data.js`). Any other null is 0, there as here
fn codebook(meta: &Value, property: &str) -> Result<Vec<f32>, String> {
    let values = meta[property]["codebook"]
        .as_array()
        .filter(|values| values.len() == CODEBOOK_LENGTH)
        .ok_or_else(|| format!("SOG: no {property} codebook of {CODEBOOK_LENGTH} values"))?;
    let mut book: Vec<f32> = values
        .iter()
        .map(|value| value.as_f64().unwrap_or(0.0) as f32)
        .collect();

    if values[0].is_null() {
        book[0] = book[1] + (book[1] - book[CODEBOOK_LENGTH - 1]) / 255.0;
    }

    Ok(book)
}

/// Three floats of the metadata (the means' `mins`, `maxs`)
fn triple(meta: &Value, key: &str) -> Result<[f32; 3], String> {
    let v = &meta["means"][key];
    let at = |i: usize| {
        v[i].as_f64()
            .map(|x| x as f32)
            .ok_or_else(|| format!("SOG: no means {key}"))
    };

    Ok([at(0)?, at(1)?, at(2)?])
}

/// The splats of a SOG file, as stored (the scene's own axes)
///
/// # Errors
///
/// Not a SOG of version 2 or 3, an entry missing or malformed, more splats than `MAX_SPLATS`
pub fn decode(bytes: &[u8]) -> Result<Stored, String> {
    let entries = isard_data::zip::entries(bytes).map_err(|e| format!("SOG: {e}"))?;
    let entry = |name: &str| -> Result<Cow<'_, [u8]>, String> {
        entries
            .iter()
            .find(|entry| entry.name == name)
            .ok_or_else(|| format!("SOG: no {name}"))?
            .bytes()
            .map_err(|e| format!("SOG: {e}"))
    };
    let meta: Value = serde_json::from_slice(&entry("meta.json")?).map_err(|e| format!("SOG: meta.json: {e}"))?;
    let version = Version::of(&meta)?;
    let count = meta["count"]
        .as_u64()
        .and_then(|c| usize::try_from(c).ok())
        .filter(|&c| c <= MAX_SPLATS)
        .ok_or("SOG: no count, or too many splats")?;
    let image = |property: &str, file: usize| -> Result<Vec<u8>, String> {
        let name = meta[property]["files"][file]
            .as_str()
            .ok_or_else(|| format!("SOG: no {property} image"))?;

        pixels(&entry(name)?, count)
    };
    let (mins, maxs) = (triple(&meta, "mins")?, triple(&meta, "maxs")?);
    let (lower, upper) = (image("means", 0)?, image("means", 1)?);
    let quats = image("quats", 0)?;
    let scales = image("scales", 0)?;
    let sh0 = image("sh0", 0)?;
    let scale_book = codebook(&meta, "scales")?;
    let color_book = codebook(&meta, "sh0")?;
    let mut stored = Stored::default();

    for i in 0..count {
        let p = i * 4;
        // The 16 bits of each axis, from the log domain back to the scene's units
        let center = std::array::from_fn(|axis| {
            let q = f32::from(u16::from(upper[p + axis]) << 8 | u16::from(lower[p + axis])) / 65535.0;
            let n = mins[axis] + (maxs[axis] - mins[axis]) * q;

            n.signum() * (n.abs().exp() - 1.0)
        });

        stored.centers.push(center);
        stored
            .rotations
            .push(version.rotation([quats[p], quats[p + 1], quats[p + 2], quats[p + 3]]));
        stored
            .scales
            .push([0, 1, 2].map(|k| scale_book[usize::from(scales[p + k])].exp()));
        stored
            .colors
            .push([0, 1, 2].map(|k| 0.5 + color_book[usize::from(sh0[p + k])] * SH_C0));
        stored.opacities.push(version.opacity(sh0[p + 3]));
    }

    Ok(stored)
}

/// Whether each splat (its center) is in the scene's box: the box of its 1st to 99th percentiles on each axis, twice
/// as large about its middle, from a sample of the splats (isard's own rule: a capture has stray splats far from it)
#[must_use]
pub fn core(centers: &[[f32; 3]]) -> Vec<bool> {
    let step = (centers.len() / 65_536).max(1);
    let bounds: [[f32; 2]; 3] = std::array::from_fn(|axis| {
        let mut sample: Vec<f32> = centers.iter().step_by(step).map(|c| c[axis]).collect();

        sample.sort_unstable_by(f32::total_cmp);

        let at = |q: f32| {
            sample
                .get(((sample.len().saturating_sub(1)) as f32 * q) as usize)
                .copied()
                .unwrap_or(0.0)
        };
        let (lo, hi) = (at(0.01), at(0.99));
        let (middle, half) = (f32::midpoint(lo, hi), (hi - lo).max(1e-6));

        [middle - half, middle + half]
    });

    centers
        .iter()
        .map(|c| (0..3).all(|axis| c[axis] >= bounds[axis][0] && c[axis] <= bounds[axis][1]))
        .collect()
}

#[cfg(test)]
mod tests {
    /// The signature of a zip's local file header
    const LOCAL: u32 = 0x0403_4b50;
    /// The signature of an entry of a zip's central directory
    const CENTRAL: u32 = 0x0201_4b50;
    /// The signature of the end of the central directory
    const END: u32 = 0x0605_4b50;
    use super::*;

    /// A zip of one stored entry, as SOG writes them
    fn zip(name: &str, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let header = |out: &mut Vec<u8>, signature: u32, central: bool| {
            out.extend(signature.to_le_bytes());
            if central {
                out.extend([20, 0]);
            }
            out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend([0, 0]);
        };

        header(&mut out, LOCAL, false);
        out.extend(name.as_bytes());
        out.extend(data);

        let directory = out.len();

        header(&mut out, CENTRAL, true);
        out.extend([0; 14]);
        out.extend(name.as_bytes());

        let size = out.len() - directory;

        out.extend(END.to_le_bytes());
        out.extend([0, 0, 0, 0, 1, 0, 1, 0]);
        out.extend((size as u32).to_le_bytes());
        out.extend((directory as u32).to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn keeps_the_far_splats_apart() {
        let mut centers: Vec<[f32; 3]> = (0..1000)
            .map(|i| [(i % 10) as f32, (i / 10 % 10) as f32, (i / 100) as f32])
            .collect();

        centers.push([5000.0, 0.0, 0.0]);

        let core = core(&centers);

        assert!(core[..1000].iter().all(|&c| c));
        assert!(!core[1000]);
    }

    #[test]
    fn refuses_what_is_not_a_sog() {
        let refusal = |bytes: &[u8]| decode(bytes).err().unwrap_or_default();

        assert!(refusal(b"PK\x03\x04 nothing else").starts_with("SOG: "));
        assert_eq!(
            refusal(&zip("meta.json", b"{\"version\":1}")),
            "SOG: neither version 2 nor version 3"
        );
        assert_eq!(
            refusal(&zip("meta.json", b"{\"version\":4}")),
            "SOG: neither version 2 nor version 3"
        );
    }
}
