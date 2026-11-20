//! A KTX2 image (Basis Universal: `KHR_texture_basisu`) transcoded for the GPU (feature `basis`, `basisu`): into the
//! best block format the GPU reads, as the page's decoding workers transcoded it with the reference C++ transcoder
//! (`basisu` is its port, byte for byte), its mip levels as the file holds them.

use super::Level;

/// The compressed formats a GPU reads (the page's `TextureFormats`, the device's features natively)
#[derive(Clone, Copy, Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the page's `TextureFormats`, a flag per family the GPU reads"
)]
pub struct Formats {
    /// ASTC (phones, Apple's GPUs)
    pub astc: bool,
    /// BC7 (BPTC: desktops)
    pub bptc: bool,
    /// ETC2 (phones)
    pub etc: bool,
    /// BC1 and BC3 (S3TC: desktops)
    pub s3tc: bool,
}

/// A transcoded image: its format (a WebGL constant, as `CompressedTexture::format`) and its mip levels
#[derive(Debug)]
pub struct Transcoded {
    /// `COMPRESSED_RGBA_ASTC_4x4_KHR`, `COMPRESSED_RGBA_BPTC_UNORM`, `COMPRESSED_RGBA8_ETC2_EAC`,
    /// `COMPRESSED_RGB8_ETC2`, `COMPRESSED_RGBA_S3TC_DXT5_EXT`, `COMPRESSED_RGB_S3TC_DXT1_EXT` or `RGBA8`
    pub format: u32,
    /// From the largest
    pub levels: Vec<Level>,
}

/// `COMPRESSED_RGBA_ASTC_4x4_KHR`
pub const ASTC_4X4: u32 = 0x93b0;
/// `COMPRESSED_RGBA_BPTC_UNORM` (BC7)
pub const BC7: u32 = 0x8e8c;
/// `COMPRESSED_RGBA8_ETC2_EAC`
pub const ETC2_RGBA: u32 = 0x9278;
/// `COMPRESSED_RGB8_ETC2` (ETC1 read as ETC2)
pub const ETC2_RGB: u32 = 0x9274;
/// `COMPRESSED_RGBA_S3TC_DXT5_EXT` (BC3)
pub const BC3: u32 = 0x83f3;
/// `COMPRESSED_RGB_S3TC_DXT1_EXT` (BC1)
pub const BC1: u32 = 0x83f0;
/// `RGBA8`, uncompressed
pub const RGBA8: u32 = 0x8058;

/// The format a GPU of `formats` best reads an image in (`alpha`: with transparent texels), and Basis's own for it
const fn target(formats: Formats, alpha: bool) -> (basisu::TargetFormat, u32) {
    use basisu::TargetFormat;

    if formats.astc {
        (TargetFormat::Astc4x4Rgba, ASTC_4X4)
    } else if formats.bptc {
        (TargetFormat::Bc7Rgba, BC7)
    } else if formats.etc {
        if alpha {
            (TargetFormat::Etc2Rgba, ETC2_RGBA)
        } else {
            (TargetFormat::Etc1Rgb, ETC2_RGB)
        }
    } else if formats.s3tc {
        if alpha {
            (TargetFormat::Bc3Rgba, BC3)
        } else {
            (TargetFormat::Bc1Rgb, BC1)
        }
    } else {
        (TargetFormat::Rgba32, RGBA8)
    }
}

/// A KTX2 image transcoded for a GPU of `formats`
///
/// # Errors
///
/// Not a Basis Universal KTX2 file, or one that cannot be transcoded
pub fn transcode(bytes: &[u8], formats: Formats) -> Result<Transcoded, String> {
    let ktx2 = |e: basisu::Error| format!("KTX2: {e:?}");
    let file = basisu::Transcoder::new(bytes).map_err(ktx2)?;
    let (target, format) = target(formats, file.has_alpha());
    let levels = (0..file.level_count())
        .map(|level| {
            let info = file.image_level_info(level).map_err(ktx2)?;
            let data = file.transcode(level, target, basisu::DecodeFlags::NONE).map_err(ktx2)?;

            Ok(Level {
                width: info.width,
                height: info.height,
                data,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    Ok(Transcoded { format, levels })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LILLE: &[u8] = include_bytes!("../../data/lille_ktx2.glb");

    /// The KTX2 image of the Lille tile (`lille_ktx2.glb`), as `decode` lists it
    fn image() -> Vec<u8> {
        let mesh = crate::decode::decode(LILLE, &glam::DMat4::IDENTITY, true, &[], &[]).unwrap();
        let (bytes, mime) = &mesh.images[0];

        assert_eq!(mime, "image/ktx2");

        bytes.to_vec()
    }

    #[test]
    fn each_gpu_gets_its_format_and_every_level() {
        let image = image();

        for (formats, format, bytes_per_block) in [
            (
                Formats {
                    astc: true,
                    ..Formats::default()
                },
                ASTC_4X4,
                16,
            ),
            (
                Formats {
                    bptc: true,
                    ..Formats::default()
                },
                BC7,
                16,
            ),
            (
                Formats {
                    etc: true,
                    ..Formats::default()
                },
                ETC2_RGB,
                8,
            ),
            (
                Formats {
                    s3tc: true,
                    ..Formats::default()
                },
                BC1,
                8,
            ),
        ] {
            let transcoded = transcode(&image, formats).unwrap();

            assert_eq!(transcoded.format, format);
            assert!(transcoded.levels.len() > 1);

            for level in &transcoded.levels {
                let blocks = level.width.div_ceil(4) * level.height.div_ceil(4);

                assert_eq!(level.data.len(), blocks as usize * bytes_per_block);
            }
        }

        let rgba = transcode(&image, Formats::default()).unwrap();
        let first = &rgba.levels[0];

        assert_eq!(rgba.format, RGBA8);
        assert_eq!(first.data.len(), (first.width * first.height * 4) as usize);
    }

    #[test]
    fn not_ktx2_is_an_error() {
        assert!(transcode(b"not a KTX2 file", Formats::default()).is_err());
    }
}
