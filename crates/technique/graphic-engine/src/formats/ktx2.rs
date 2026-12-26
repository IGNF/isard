//! A KTX2 image (Basis Universal: `KHR_texture_basisu`) transcoded for the GPU (feature `ktx2`, `basisu`): into the
//! best block format the GPU reads, as the page's decoding workers transcoded it with the reference C++ transcoder
//! (`basisu` is its port, byte for byte), its mip levels as the file holds them.

use super::texture::Level;
use basisu::TargetFormat;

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
    /// The block format of its levels, as Basis Universal names it (`renderer::images` says it to the GPU)
    pub format: TargetFormat,
    /// From the largest
    pub levels: Vec<Level>,
}

/// The format a GPU of `formats` best reads an image in (`alpha`: with transparent texels)
const fn target(formats: Formats, alpha: bool) -> TargetFormat {
    if formats.astc {
        TargetFormat::Astc4x4Rgba
    } else if formats.bptc {
        TargetFormat::Bc7Rgba
    } else if formats.etc {
        if alpha {
            TargetFormat::Etc2Rgba
        } else {
            TargetFormat::Etc1Rgb
        }
    } else if formats.s3tc {
        if alpha {
            TargetFormat::Bc3Rgba
        } else {
            TargetFormat::Bc1Rgb
        }
    } else {
        TargetFormat::Rgba32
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
    let format = target(formats, file.has_alpha());
    let levels = (0..file.level_count())
        .map(|level| {
            let info = file.image_level_info(level).map_err(ktx2)?;
            let data = file.transcode(level, format, basisu::DecodeFlags::NONE).map_err(ktx2)?;

            Ok(Level {
                width: info.width,
                height: info.height,
                data,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    Ok(Transcoded { format, levels })
}
