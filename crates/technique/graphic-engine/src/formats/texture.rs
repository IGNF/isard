//! An image compressed for the GPU (in the decoding workers on the page): a JPEG or PNG decoded to RGBA8 takes 4 bytes
//! a pixel and a third more for its mipmaps; in BC1 (desktops) or ETC1 (phones, read as ETC2 RGB) half a byte. Its mip
//! levels made here, by halving (the mean of each 2 × 2 pixels), then each compressed: the GPU cannot make the
//! mipmaps of a compressed texture.
//!
//! An opaque image only (a photomesh's): one with transparent pixels keeps RGBA8 (BC1's punch-through alpha would cut
//! its edges, ETC1 has none), as one whose sides are not multiples of 4 (the GPU's blocks).

/// A compressed format of 4 × 4 blocks of 8 bytes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    /// BC1 (S3TC DXT1): on desktops
    Bc1,
    /// ETC1, a subset of ETC2 RGB: on phones
    Etc1,
}

/// A mip level: its size and its blocks
#[derive(Debug)]
pub struct Level {
    /// Width in pixels
    pub width: u32,
    /// Height in pixels
    pub height: u32,
    /// Its blocks, row after row
    pub data: Vec<u8>,
}

/// The mip levels of an RGBA8 image (`width` × `height`), down to 1 × 1, compressed in `block`; None for an image with
/// transparent pixels or sides that are not multiples of 4, or `rgba` not the size of the image
#[must_use]
pub fn compress(rgba: &[u8], width: u32, height: u32, block: Block) -> Option<Vec<Level>> {
    let fits = width > 0 && height > 0 && width.is_multiple_of(4) && height.is_multiple_of(4);

    if !fits
        || rgba.len() != width as usize * height as usize * 4
        || rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 255)
    {
        return None;
    }

    let mut levels = vec![Level {
        width,
        height,
        data: encode(rgba, width, height, block),
    }];
    let mut image = Some(half(rgba, width, height));

    while let Some((pixels, w, h)) = image {
        levels.push(Level {
            width: w,
            height: h,
            data: encode(&pixels, w, h, block),
        });
        image = (w > 1 || h > 1).then(|| half(&pixels, w, h));
    }

    Some(levels)
}

/// The next mip level: each pixel the mean of the 2 × 2 under it (of the 2 × 1 or 1 × 2 along a side of 1); an odd
/// side's last column or row is left out
fn half(rgba: &[u8], width: u32, height: u32) -> (Vec<u8>, u32, u32) {
    let (w, h) = ((width / 2).max(1) as usize, (height / 2).max(1) as usize);
    let (sx, sy) = (width as usize / w, height as usize / h);
    let n = (sx * sy) as u32;
    let mut out = vec![0; w * h * 4];

    for y in 0..h {
        for x in 0..w {
            for c in 0..4 {
                let mut sum = n / 2;

                for j in 0..sy {
                    for i in 0..sx {
                        sum += u32::from(rgba[((y * sy + j) * width as usize + x * sx + i) * 4 + c]);
                    }
                }

                out[(y * w + x) * 4 + c] = (sum / n) as u8;
            }
        }
    }

    (out, w as u32, h as u32)
}

/// The blocks of an image in `block`; a side under 4 (the last mip levels) padded by repeating its pixels
fn encode(rgba: &[u8], width: u32, height: u32, block: Block) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
    let mut out = Vec::with_capacity(bw * bh * 8);

    for by in 0..bh {
        for bx in 0..bw {
            // The block's pixels by column, as ETC indexes them (pixel x, y is i = x × 4 + y)
            let pixels: [[i32; 3]; 16] = std::array::from_fn(|i| {
                let (x, y) = ((bx * 4 + i / 4).min(w - 1), (by * 4 + i % 4).min(h - 1));
                let p = (y * w + x) * 4;

                [i32::from(rgba[p]), i32::from(rgba[p + 1]), i32::from(rgba[p + 2])]
            });

            match block {
                Block::Bc1 => out.extend_from_slice(&bc1(&pixels).to_le_bytes()),
                Block::Etc1 => out.extend_from_slice(&etc1(&pixels).to_be_bytes()),
            }
        }
    }

    out
}

/// A block in BC1 (64 bits, opaque): its two colors (RGB 565) the ends of its pixels along their main axis (the
/// direction they spread most in, a few steps of power iteration on their covariance), each pixel the nearest of the
/// four colors between them
fn bc1(pixels: &[[i32; 3]; 16]) -> u64 {
    let mean: [f32; 3] = std::array::from_fn(|c| pixels.iter().map(|p| p[c] as f32).sum::<f32>() / 16.0);
    let mut covariance = [[0.0f32; 3]; 3];

    for p in pixels {
        let d = [0, 1, 2].map(|c| p[c] as f32 - mean[c]);

        for i in 0..3 {
            for j in 0..3 {
                covariance[i][j] += d[i] * d[j];
            }
        }
    }

    // From grey, unless the colors vary across it (red to green): then from the channel that varies most
    let across = covariance.iter().all(|row| row.iter().sum::<f32>().abs() < 1.0);
    let most = (0..3).fold(0, |most, c| {
        if covariance[c][c] > covariance[most][most] {
            c
        } else {
            most
        }
    });
    let mut axis = if across { covariance[most] } else { [1.0; 3] };

    for _ in 0..4 {
        let next = covariance.map(|row| row[0] * axis[0] + row[1] * axis[1] + row[2] * axis[2]);
        let length = next.iter().map(|v| v.abs()).fold(0.0, f32::max);

        if length == 0.0 {
            break;
        }

        axis = next.map(|v| v / length);
    }

    let along = |p: &[i32; 3]| (0..3).map(|c| (p[c] as f32 - mean[c]) * axis[c]).sum::<f32>();
    let (lo, hi) = pixels
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(along(p)), hi.max(along(p))));
    let length = axis.iter().map(|v| v * v).sum::<f32>().max(f32::EPSILON);
    let end = |t: f32| -> u16 {
        let [r, g, b] = [0, 1, 2].map(|c| (mean[c] + axis[c] * t / length).clamp(0.0, 255.0));

        ((r * 31.0 / 255.0 + 0.5) as u16) << 11
            | ((g * 63.0 / 255.0 + 0.5) as u16) << 5
            | (b * 31.0 / 255.0 + 0.5) as u16
    };
    // The first color the greater: four colors, opaque
    let (mut a, mut b) = (end(hi), end(lo));

    if a < b {
        (a, b) = (b, a);
    }

    if a == b {
        return u64::from(a) | u64::from(b) << 16;
    }

    let rgb = |c: u16| {
        let (r, g, b) = (i32::from(c >> 11), i32::from((c >> 5) & 63), i32::from(c & 31));

        [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)]
    };
    let (ca, cb) = (rgb(a), rgb(b));
    // Index 0: a, 1: b, 2: two thirds a, 3: a third a
    let palette = [
        ca,
        cb,
        [0, 1, 2].map(|c| (2 * ca[c] + cb[c]) / 3),
        [0, 1, 2].map(|c| (ca[c] + 2 * cb[c]) / 3),
    ];
    // Its pixels row after row, two bits each
    let indices = (0..16).fold(0u32, |bits, k| {
        let p = &pixels[(k % 4) * 4 + k / 4];
        let index = (0..4)
            .min_by_key(|&n| (0..3).map(|c| (palette[n][c] - p[c]).pow(2)).sum::<i32>())
            .unwrap_or(0);

        bits | (index as u32) << (2 * k)
    });

    u64::from(a) | u64::from(b) << 16 | u64::from(indices) << 32
}

/// ETC1's halves of a block, its pixels by column (pixel i at x = i / 4, y = i % 4): left and right, top and bottom
/// (flipped)
const ETC_HALVES: [[[usize; 8]; 2]; 2] = [
    [[0, 1, 2, 3, 4, 5, 6, 7], [8, 9, 10, 11, 12, 13, 14, 15]],
    [[0, 1, 4, 5, 8, 9, 12, 13], [2, 3, 6, 7, 10, 11, 14, 15]],
];

/// ETC1's modifier tables: each table's small and large luminance offsets
const ETC_TABLES: [[i32; 2]; 8] = [
    [2, 8],
    [5, 17],
    [9, 29],
    [13, 42],
    [18, 60],
    [24, 80],
    [33, 106],
    [47, 183],
];

/// A block in ETC1 (64 bits): of its two halves (left and right, or top and bottom: the better), each half's base
/// color the mean of its pixels, its table and each pixel's offset those nearest its pixels
fn etc1(pixels: &[[i32; 3]; 16]) -> u64 {
    [false, true]
        .into_iter()
        .map(|flip| {
            let halves = &ETC_HALVES[usize::from(flip)];
            let mean = |half: &[usize]| -> [i32; 3] {
                std::array::from_fn(|c| (half.iter().map(|&i| pixels[i][c]).sum::<i32>() + 4) / 8)
            };
            let means = [mean(&halves[0]), mean(&halves[1])];
            // 5 bits a channel and the second a difference of 3 bits where it fits, 4 bits each otherwise
            let q5 = means.map(|m| m.map(|v| (v * 31 + 127) / 255));
            let q4 = means.map(|m| m.map(|v| (v * 15 + 127) / 255));
            let differential = (0..3).all(|c| (-4..=3).contains(&(q5[1][c] - q5[0][c])));
            let bases = if differential {
                q5.map(|q| q.map(|v| (v << 3) | (v >> 2)))
            } else {
                q4.map(|q| q.map(|v| v * 17))
            };
            let fits = [0, 1].map(|k| fit(pixels, &halves[k], bases[k]));
            let colors = (0..3).fold(0u64, |bits, c| {
                let (first, second) = if differential {
                    ((q5[0][c] as u64) << 3, ((q5[1][c] - q5[0][c]) & 7) as u64)
                } else {
                    ((q4[0][c] as u64) << 4, q4[1][c] as u64)
                };

                bits | ((first | second) << (56 - c * 8))
            });
            let control = (u64::from(fits[0].1) << 37)
                | (u64::from(fits[1].1) << 34)
                | (u64::from(differential) << 33)
                | (u64::from(flip) << 32);

            (
                fits[0].0 + fits[1].0,
                colors | control | u64::from(fits[0].2 | fits[1].2),
            )
        })
        .min_by_key(|&(error, _)| error)
        .map_or(0, |(_, bits)| bits)
}

/// A half's best table for its base color: its squared error, the table, and its pixels' indices (the high bits in
/// the upper 16, the low in the lower 16). An offset `o` moves the three channels alike: a pixel's error,
/// Σ (base + o − pixel)², is its error at the base plus 3o² − 2oΣ(pixel − base), the clamping to 0-255 left out
fn fit(pixels: &[[i32; 3]; 16], half: &[usize; 8], base: [i32; 3]) -> (u64, u8, u32) {
    let (mut sums, mut at_base) = ([0; 8], 0);

    for (k, &i) in half.iter().enumerate() {
        for c in 0..3 {
            let d = pixels[i][c] - base[c];

            sums[k] += d;
            at_base += d * d;
        }
    }

    let mut best = (u64::MAX, 0, 0);

    for (table, &[small, large]) in ETC_TABLES.iter().enumerate() {
        // Index 0: + small, 1: + large, 2: − small, 3: − large
        let (mut error, mut bits) = (at_base, 0u32);

        for (k, &i) in half.iter().enumerate() {
            // The offset nearest Σ(pixel − base) / 3: its sign, then small or large by the midpoint between them
            let (sum, negative) = (sums[k].abs(), sums[k] < 0);
            let (offset, far) = if 2 * sum < 3 * (small + large) {
                (small, 0)
            } else {
                (large, 1)
            };
            let index = (u32::from(negative) << 1) | far;

            error += 3 * offset * offset - 2 * offset * sum;
            bits |= ((index >> 1) << (16 + i)) | ((index & 1) << i);
        }

        if (error as u64) < best.0 {
            best = (error as u64, table as u8, bits);
        }
    }

    best
}

#[cfg(test)]
mod tests {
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

    /// A loss hard to see (dB): what is asked of the compressed images, which stand at 38 in one format and 35 in the
    /// other. A block read with another table or turned falls well under it
    const CLOSE: f64 = 30.0;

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

        assert!(psnr(&rgba, &back) > CLOSE, "{}", psnr(&rgba, &back));
    }

    #[test]
    fn etc1_read_as_etc2_rgb() {
        // ETC2 reads a differential block whose second color falls outside 0-31 as another mode: never written
        let rgba = image(32, 32);
        let level = &compress(&rgba, 32, 32, Block::Etc1).unwrap()[0];
        let blocks = level.data.as_chunks::<8>().0.iter().map(|b| u64::from_be_bytes(*b));
        let differential: Vec<u64> = blocks.filter(|b| b >> 33 & 1 == 1).collect();

        assert_ne!(differential.len(), 0, "no differential block to check");
        for block in differential {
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

        assert!(psnr(&rgba, &back) > CLOSE, "{}", psnr(&rgba, &back));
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

    /// ETC1's intensity modifiers by table and by pixel index (its high bit, then its low bit), from the Khronos Data
    /// Format Specification ("ETC1 compressed texture image formats": the tables `cw` and the mapping from pixel index
    /// values to modifiers)
    const SPECIFIED_MODIFIERS: [[i32; 4]; 8] = [
        [2, 8, -2, -8],
        [5, 17, -5, -17],
        [9, 29, -9, -29],
        [13, 42, -13, -42],
        [18, 60, -18, -60],
        [24, 80, -24, -80],
        [33, 106, -33, -106],
        [47, 183, -47, -183],
    ];

    #[test]
    fn etc1_tables_are_the_specification_s() {
        let written = ETC_TABLES.map(|[small, large]| [small, large, -small, -large]);

        assert_eq!(written, SPECIFIED_MODIFIERS);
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
            let offset = SPECIFIED_MODIFIERS[tables[half]][index as usize];

            bases[half].map(|v| (v + offset).clamp(0, 255))
        })
    }

    #[test]
    fn a_bc1_block_from_red_to_green_keeps_both() {
        // Half its columns of one, half of the other: their sum is the same, so that they vary across grey
        let pixels = std::array::from_fn(|i| if i < 8 { [255, 0, 0] } else { [0, 255, 0] });
        let block = super::bc1(&pixels);
        let mut ends = [block as u16, (block >> 16) as u16];

        ends.sort_unstable();

        // RGB 565: green is 63 << 5, red 31 << 11
        assert_eq!(ends, [63 << 5, 31 << 11]);
    }
}
