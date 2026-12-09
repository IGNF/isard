//! A small SOG file written for the tests and the benchmark (no real one in the repository): `count` splats in a zip of
//! stored entries, its `meta.json` and lossless WebP images as `PlayCanvas`'s SOG version 2 lays them out, their values
//! pseudo-random but always the same.

use image_webp::{ColorType, WebPEncoder};

/// A zip of stored entries, as SOG writes them
fn zip(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut directory = Vec::new();

    for (name, data) in entries {
        let local = out.len() as u32;
        let sizes = |out: &mut Vec<u8>| {
            out.extend([0; 4]);
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend([0, 0]);
        };

        // Local header: version, flags, method 0 (stored), time, date, then the CRC, sizes, name and extra lengths
        out.extend(0x0403_4b50_u32.to_le_bytes());
        out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        sizes(&mut out);
        out.extend(name.as_bytes());
        out.extend(data);

        // Its central entry: the same, with the comment's length, the disk, the attributes and the local offset
        directory.extend(0x0201_4b50_u32.to_le_bytes());
        directory.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        sizes(&mut directory);
        directory.extend([0; 10]);
        directory.extend(local.to_le_bytes());
        directory.extend(name.as_bytes());
    }

    let start = out.len() as u32;
    let count = entries.len() as u16;

    out.extend(&directory);
    out.extend(0x0605_4b50_u32.to_le_bytes());
    out.extend([0, 0, 0, 0]);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((directory.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// A lossless WebP of RGBA pixels, `side` × `side`
fn webp(pixels: &[u8], side: u32) -> Vec<u8> {
    let mut out = Vec::new();

    WebPEncoder::new(&mut out)
        .encode(pixels, side, side, ColorType::Rgba8)
        .expect("a WebP");
    out
}

/// A SOG file of `side` × `side` splats
pub fn sog(side: u32) -> Vec<u8> {
    let count = (side * side) as usize;
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;

        (state >> 24) as u8
    };
    let mut image = |alpha: &mut dyn FnMut(usize) -> u8| -> Vec<u8> {
        (0..count)
            .flat_map(|i| [next(), next(), next(), alpha(i)])
            .collect::<Vec<_>>()
    };
    let lower = image(&mut |_| 255);
    let upper = image(&mut |_| 255);
    // The largest of each rotation's components (252 + its index) in the alpha
    let quats = image(&mut |i| 252 + (i % 4) as u8);
    let scales = image(&mut |_| 255);
    let colors = image(&mut |i| (i * 7 % 256) as u8);
    let book = |from: f32, to: f32| -> Vec<f32> { (0..256).map(|i| from + (to - from) * i as f32 / 255.0).collect() };
    let meta = serde_json::json!({
        "version": 2,
        "count": count,
        "means": {"mins": [-3.0, -3.0, -1.0], "maxs": [3.0, 3.0, 1.0], "files": ["means_l.webp", "means_u.webp"]},
        "scales": {"codebook": book(-6.0, -1.0), "files": ["scales.webp"]},
        "quats": {"files": ["quats.webp"]},
        "sh0": {"codebook": book(-2.0, 2.0), "files": ["sh0.webp"]},
    });

    zip(&[
        ("meta.json", serde_json::to_vec(&meta).expect("JSON")),
        ("means_l.webp", webp(&lower, side)),
        ("means_u.webp", webp(&upper, side)),
        ("quats.webp", webp(&quats, side)),
        ("scales.webp", webp(&scales, side)),
        ("sh0.webp", webp(&colors, side)),
    ])
}
