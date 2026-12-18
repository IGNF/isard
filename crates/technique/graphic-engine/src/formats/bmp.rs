//! BMP pictures written: RGBA pixels as they are behind a header, for pixels made here that a platform's image
//! decoder then reads like any picture (a browser's, `image` natively), with nothing to decompress.

/// Bytes of the file header, then of the picture's (`BITMAPV4HEADER`: the first with a mask for alpha)
const FILE_HEADER: u32 = 14;
const PICTURE_HEADER: u32 = 108;

/// A picture of `width` × `height` RGBA pixels (rows from the top, straight alpha) as a BMP file: 32 bits a pixel,
/// its channels named by masks in the bytes' order, so that the pixels are copied as they are
#[must_use]
pub fn rgba(pixels: &[u8], width: usize, height: usize) -> Vec<u8> {
    let data = (width * height * 4) as u32;
    let mut out = Vec::with_capacity((FILE_HEADER + PICTURE_HEADER + data) as usize);

    // The file header: `BM`, the file's size, four reserved bytes, where the pixels start
    out.extend_from_slice(b"BM");

    let mut number = |value: u32| out.extend_from_slice(&value.to_le_bytes());

    number(FILE_HEADER + PICTURE_HEADER + data);
    number(0);
    number(FILE_HEADER + PICTURE_HEADER);
    // The picture's header: its size, a negative height for rows from the top, one plane of 32 bits, its channels by
    // masks (`BI_BITFIELDS`, 3), the data's size, 72 dots an inch (2835 a metre), no palette
    number(PICTURE_HEADER);
    number(width as u32);
    number((height as i32).wrapping_neg() as u32);
    number(1 | (32 << 16));
    number(3);
    number(data);
    number(2835);
    number(2835);
    number(0);
    number(0);
    // Red, green, blue and alpha: the first to the fourth byte of a pixel
    number(0x0000_00ff);
    number(0x0000_ff00);
    number(0x00ff_0000);
    number(0xff00_0000);
    // sRGB colors (`LCS_sRGB`), its endpoints and gammas unused
    number(u32::from_be_bytes(*b"sRGB"));
    for _ in 0..12 {
        number(0);
    }
    out.extend_from_slice(pixels.get(..data as usize).unwrap_or(pixels));

    out
}

#[cfg(test)]
mod tests {
    use super::rgba;

    #[test]
    fn a_picture_is_its_pixels_behind_a_header_of_122_bytes() {
        let pixels = [1, 2, 3, 255, 4, 5, 6, 0];
        let file = rgba(&pixels, 2, 1);

        assert_eq!(&file[..2], b"BM");
        assert_eq!(file[2..6], 130_u32.to_le_bytes());
        assert_eq!(file[10..14], 122_u32.to_le_bytes());
        // Two pixels across, one row from the top
        assert_eq!(file[18..22], 2_i32.to_le_bytes());
        assert_eq!(file[22..26], (-1_i32).to_le_bytes());
        assert_eq!(file[122..], pixels);
    }
}
