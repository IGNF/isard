use super::*;

/// An opaque photo-like image: smooth gradients and a sharp edge
fn image(width: u32, height: u32) -> Vec<u8> {
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let edge = if x > width / 2 { 60 } else { 0 };

            [
                (x * 255 / width) as u8,
                (y * 255 / height) as u8,
                (128 + edge - (x + y) % 32) as u8,
                255,
            ]
        })
        .collect()
}

/// Peak signal-to-noise ratio of `b` against `a` over RGB (dB)
fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let (sum, n) = a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .flat_map(|(p, q)| (0..3).map(move |c| f64::from(p[c]) - f64::from(q[c])))
        .fold((0.0, 0.0), |(s, n), d| (s + d * d, n + 1.0));

    10.0 * (255.0 * 255.0 / (sum / n)).log10()
}

#[test]
fn bc1_levels_down_to_one_pixel() {
    let levels = compress(&image(64, 32), 64, 32, Block::Bc1).unwrap();
    let sizes: Vec<_> = levels.iter().map(|l| (l.width, l.height, l.data.len())).collect();

    assert_eq!(
        sizes,
        [
            (64, 32, 1024),
            (32, 16, 256),
            (16, 8, 64),
            (8, 4, 16),
            (4, 2, 8),
            (2, 1, 8),
            (1, 1, 8)
        ]
    );
}

#[test]
fn etc1_close_to_the_image() {
    let rgba = image(64, 64);
    let level = &compress(&rgba, 64, 64, Block::Etc1).unwrap()[0];
    let back = decoded(&level.data, 64, decode_etc1);

    assert!(psnr(&rgba, &back) > 30.0, "{}", psnr(&rgba, &back));
}

#[test]
fn etc1_read_as_etc2_rgb() {
    // ETC2 reads a differential block whose second color falls outside 0-31 as another mode: never written
    let rgba = image(32, 32);
    let level = &compress(&rgba, 32, 32, Block::Etc1).unwrap()[0];
    let blocks = level.data.as_chunks::<8>().0.iter().map(|b| u64::from_be_bytes(*b));

    for block in blocks.filter(|b| b >> 33 & 1 == 1) {
        for c in 0..3 {
            let first = (block >> (59 - c * 8) & 31) as i32;
            let delta = ((block >> (56 - c * 8) & 7) as i32 ^ 4) - 4;

            assert!((0..=31).contains(&(first + delta)));
        }
    }
}

#[test]
fn bc1_close_to_the_image() {
    let rgba = image(64, 64);
    let level = &compress(&rgba, 64, 64, Block::Bc1).unwrap()[0];
    let back = decoded(&level.data, 64, decode_bc1);

    assert!(psnr(&rgba, &back) > 30.0, "{}", psnr(&rgba, &back));
}

#[test]
fn transparent_or_odd_images_left_out() {
    let mut rgba = image(8, 8);

    assert!(compress(&rgba, 8, 6, Block::Bc1).is_none());
    rgba[3] = 254;
    assert!(compress(&rgba, 8, 8, Block::Bc1).is_none());
    assert!(compress(&image(6, 8), 6, 8, Block::Etc1).is_none());
}

#[test]
fn halving_averages() {
    let rgba = [0, 0, 0, 255, 255, 255, 255, 255, 100, 100, 100, 255, 101, 101, 101, 255];

    assert_eq!(half(&rgba, 2, 2).0, [114, 114, 114, 255]);
    assert_eq!(half(&rgba, 4, 1).0, [128, 128, 128, 255, 101, 101, 101, 255]);
}

/// The pixels of a block (RGB, row after row) as the GPU reads them
type Decoder = fn([u8; 8]) -> [[i32; 3]; 16];

/// An image of `size` × `size` in blocks of 8 bytes as RGBA8, read with `decode`
fn decoded(data: &[u8], size: usize, decode: Decoder) -> Vec<u8> {
    let mut out = vec![255; size * size * 4];
    let blocks = size / 4;

    for (k, block) in data.as_chunks::<8>().0.iter().enumerate() {
        for (p, color) in decode(*block).iter().enumerate() {
            let (x, y) = ((k % blocks) * 4 + p % 4, (k / blocks) * 4 + p / 4);

            for c in 0..3 {
                out[(y * size + x) * 4 + c] = color[c] as u8;
            }
        }
    }

    out
}

/// A BC1 block, opaque (its first color the greater: four colors)
fn decode_bc1(bytes: [u8; 8]) -> [[i32; 3]; 16] {
    let block = u64::from_le_bytes(bytes);
    let rgb = |c: u64| {
        let (r, g, b) = ((c >> 11 & 31) as i32, (c >> 5 & 63) as i32, (c & 31) as i32);

        [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)]
    };
    let (a, b) = (rgb(block & 0xffff), rgb(block >> 16 & 0xffff));
    let palette = [
        a,
        b,
        [0, 1, 2].map(|c| (2 * a[c] + b[c]) / 3),
        [0, 1, 2].map(|c| (a[c] + 2 * b[c]) / 3),
    ];

    std::array::from_fn(|p| palette[(block >> (32 + 2 * p) & 3) as usize])
}

/// An ETC1 block (the Khronos specification)
fn decode_etc1(bytes: [u8; 8]) -> [[i32; 3]; 16] {
    let block = u64::from_be_bytes(bytes);
    let (differential, flip) = (block >> 33 & 1 == 1, block >> 32 & 1 == 1);
    let bases: [[i32; 3]; 2] = if differential {
        let first = [0, 1, 2].map(|c| (block >> (59 - c * 8) & 31) as i32);
        let second = [0, 1, 2].map(|c| first[c] + ((block >> (56 - c * 8) & 7) as i32 ^ 4) - 4);

        [first, second].map(|q| q.map(|v| (v << 3) | (v >> 2)))
    } else {
        [60, 56].map(|shift| [0, 1, 2].map(|c| (block >> (shift - c * 8) & 15) as i32 * 17))
    };
    let tables = [(block >> 37 & 7) as usize, (block >> 34 & 7) as usize];

    std::array::from_fn(|p| {
        let (x, y) = (p % 4, p / 4);
        let half = usize::from(if flip { y >= 2 } else { x >= 2 });
        let i = x * 4 + y;
        let index = (block >> (16 + i) & 1) << 1 | (block >> i & 1);
        let [small, large] = ETC_TABLES[tables[half]];
        let offset = [small, large, -small, -large][index as usize];

        bases[half].map(|v| (v + offset).clamp(0, 255))
    })
}
