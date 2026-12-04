//! A KTX2 image (Basis Universal: `KHR_texture_basisu`) transcoded for the GPU (feature `ktx2`, `basisu`): into the
//! best block format the GPU reads, as the page's decoding workers transcoded it with the reference C++ transcoder
//! (`basisu` is its port, byte for byte), its mip levels as the file holds them.

use super::texture::Level;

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

/// A transcoded image: its format and its mip levels
#[derive(Debug)]
pub struct Transcoded {
    /// The block format of its levels
    pub format: Format,
    /// From the largest
    pub levels: Vec<Level>,
}

/// The formats an image is transcoded to: the renderer gives each its texture format
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// ASTC 4 × 4, RGBA
    Astc4x4,
    /// BC7 (BPTC), RGBA
    Bc7,
    /// ETC2 RGBA (with EAC alpha)
    Etc2Rgba,
    /// ETC1, read as ETC2 RGB
    Etc2Rgb,
    /// BC3 (S3TC DXT5), RGBA
    Bc3,
    /// BC1 (S3TC DXT1), RGB
    Bc1,
    /// RGBA8, uncompressed
    Rgba8,
}

/// The format a GPU of `formats` best reads an image in (`alpha`: with transparent texels), and Basis's own for it
const fn target(formats: Formats, alpha: bool) -> (basisu::TargetFormat, Format) {
    use basisu::TargetFormat;

    if formats.astc {
        (TargetFormat::Astc4x4Rgba, Format::Astc4x4)
    } else if formats.bptc {
        (TargetFormat::Bc7Rgba, Format::Bc7)
    } else if formats.etc {
        if alpha {
            (TargetFormat::Etc2Rgba, Format::Etc2Rgba)
        } else {
            (TargetFormat::Etc1Rgb, Format::Etc2Rgb)
        }
    } else if formats.s3tc {
        if alpha {
            (TargetFormat::Bc3Rgba, Format::Bc3)
        } else {
            (TargetFormat::Bc1Rgb, Format::Bc1)
        }
    } else {
        (TargetFormat::Rgba32, Format::Rgba8)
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
