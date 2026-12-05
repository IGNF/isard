//! Gaussian splats in a SOG file (`PlayCanvas`'s Spatially Ordered Gaussians, version 2): a zip, its entries stored,
//! of a `meta.json` and lossless WebP images, a splat a pixel in rows: the means' low and high bytes, the rotations
//! (smallest three), the scales and the colors as indices into codebooks, the opacity in the colors' alpha. The higher
//! degrees of the spherical harmonics (`shN`) are left out, as for the other splats.

use isard_graphic_engine::formats::gltf::splats::{SH_C0, Stored};
use serde_json::Value;

/// The signature of a zip's local file header
const LOCAL: u32 = 0x0403_4b50;
/// The signature of an entry of a zip's central directory
const CENTRAL: u32 = 0x0201_4b50;
/// The signature of the end of the central directory
const END: u32 = 0x0605_4b50;
/// More splats than this: not a file to draw in one piece
const MAX_SPLATS: usize = 32 << 20;

/// The little-endian u16 at `at`, an error past the end
fn u16_at(bytes: &[u8], at: usize) -> Result<u16, String> {
    bytes
        .get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| "SOG: truncated zip".to_owned())
}

/// The little-endian u32 at `at`, an error past the end
fn u32_at(bytes: &[u8], at: usize) -> Result<u32, String> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| "SOG: truncated zip".to_owned())
}

/// The entries of a zip stored without compression: their names and bytes, from its central directory
fn entries(bytes: &[u8]) -> Result<Vec<(String, &[u8])>, String> {
    // The end of the central directory: within the last 64 KB (its comment), searched backwards
    let from = bytes.len().saturating_sub(22 + 0xffff);
    let end = (from..bytes.len().saturating_sub(21))
        .rev()
        .find(|&at| u32_at(bytes, at).is_ok_and(|s| s == END))
        .ok_or("SOG: no zip directory")?;
    let count = usize::from(u16_at(bytes, end + 10)?);
    let mut at = u32_at(bytes, end + 16)? as usize;
    let mut out = Vec::with_capacity(count);

    for _ in 0..count {
        if u32_at(bytes, at)? != CENTRAL {
            return Err("SOG: malformed zip directory".to_owned());
        }

        let method = u16_at(bytes, at + 10)?;
        let size = u32_at(bytes, at + 20)? as usize;
        let name_len = usize::from(u16_at(bytes, at + 28)?);
        let extra_len = usize::from(u16_at(bytes, at + 30)?);
        let comment_len = usize::from(u16_at(bytes, at + 32)?);
        let local = u32_at(bytes, at + 42)? as usize;
        let name = bytes.get(at + 46..at + 46 + name_len).ok_or("SOG: truncated zip")?;

        if method != 0 {
            return Err("SOG: a compressed zip entry (SOG stores them)".to_owned());
        }
        if u32_at(bytes, local)? != LOCAL {
            return Err("SOG: malformed zip entry".to_owned());
        }

        // The data after the local header, its own name and extra field
        let start = local + 30 + usize::from(u16_at(bytes, local + 26)?) + usize::from(u16_at(bytes, local + 28)?);
        // A size read from the file: its end checked (on wasm32, a sum past 4 GB wraps)
        let data = start
            .checked_add(size)
            .and_then(|end| bytes.get(start..end))
            .ok_or("SOG: truncated zip entry")?;

        out.push((String::from_utf8_lossy(name).into_owned(), data));
        at += 46 + name_len + extra_len + comment_len;
    }

    Ok(out)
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

/// A codebook of 256 floats from the metadata
fn codebook(meta: &Value, property: &str) -> Result<Vec<f32>, String> {
    let book: Vec<f32> = meta[property]["codebook"]
        .as_array()
        .ok_or_else(|| format!("SOG: no {property} codebook"))?
        .iter()
        .map(|v| v.as_f64().unwrap_or(0.0) as f32)
        .collect();

    if book.len() == 256 {
        Ok(book)
    } else {
        Err(format!("SOG: a {property} codebook not of 256"))
    }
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
/// Not a SOG of version 2, an entry missing or malformed, more splats than `MAX_SPLATS`
pub fn decode(bytes: &[u8]) -> Result<Stored, String> {
    let entries = entries(bytes)?;
    let entry = |name: &str| {
        entries
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, data)| *data)
            .ok_or_else(|| format!("SOG: no {name}"))
    };
    let meta: Value = serde_json::from_slice(entry("meta.json")?).map_err(|e| format!("SOG: meta.json: {e}"))?;

    if meta["version"].as_u64() != Some(2) {
        return Err("SOG: not of version 2".to_owned());
    }

    let count = meta["count"]
        .as_u64()
        .and_then(|c| usize::try_from(c).ok())
        .filter(|&c| c <= MAX_SPLATS)
        .ok_or("SOG: no count, or too many splats")?;
    let image = |property: &str, file: usize| -> Result<Vec<u8>, String> {
        let name = meta[property]["files"][file]
            .as_str()
            .ok_or_else(|| format!("SOG: no {property} image"))?;

        pixels(entry(name)?, count)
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
        // The smallest three (w, x, y, z), the largest left out (its index in the alpha) and rebuilt
        let kept = [0, 1, 2].map(|k| (f32::from(quats[p + k]) / 255.0 - 0.5) * std::f32::consts::SQRT_2);
        let largest = usize::from(quats[p + 3].saturating_sub(252)).min(3);
        let rebuilt = (1.0 - kept.iter().map(|c| c * c).sum::<f32>()).max(0.0).sqrt();
        let mut wxyz = [0.0; 4];
        let mut next = kept.iter();

        for (k, slot) in wxyz.iter_mut().enumerate() {
            *slot = if k == largest {
                rebuilt
            } else {
                *next.next().unwrap_or(&0.0)
            };
        }

        stored.centers.push(center);
        stored.rotations.push([wxyz[1], wxyz[2], wxyz[3], wxyz[0]]);
        stored
            .scales
            .push([0, 1, 2].map(|k| scale_book[usize::from(scales[p + k])].exp()));
        stored
            .colors
            .push([0, 1, 2].map(|k| 0.5 + color_book[usize::from(sh0[p + k])] * SH_C0));
        stored.opacities.push(f32::from(sh0[p + 3]) / 255.0);
    }

    Ok(stored)
}

/// Whether each splat (its center) is in the scene's box: the box of its 1st to 99th percentiles on each axis, twice
/// as large about its middle, from a sample of the splats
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
    fn reads_a_stored_zip() {
        let bytes = zip("meta.json", b"{\"version\":2}");
        let entries = entries(&bytes).unwrap();

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, "meta.json");
        assert_eq!(entries[0].1, b"{\"version\":2}");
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
        assert!(entries(b"PK\x03\x04 nothing else").is_err());
        assert!(decode(&zip("meta.json", b"{\"version\":1}")).is_err());
    }
}
