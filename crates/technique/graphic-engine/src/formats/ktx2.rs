//! A KTX2 image (Basis Universal: `KHR_texture_basisu`) transcoded for the GPU (feature `ktx2`, `basisu`): into the
//! best block format the GPU reads, its mip levels as the file holds them (`basisu`: the reference C++ transcoder
//! ported to Rust; what it gives in the formats `target` chooses is the reference's, byte for byte: `tests/ktx2.rs`).
//! The sizes its header announces are checked first: the transcoder allocates them.

use super::bytes::u32_at;
use super::texture::Level;
use basisu::TargetFormat;
use isard_data::bounds;

/// The compressed formats a GPU reads (the features of its device)
#[derive(Clone, Copy, Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a flag per family of formats, each independent of the others"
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

/// The format a GPU of `formats` best reads an image in (`alpha`: with transparent texels).
///
/// An `etc1s` image never goes to ASTC or BC7: `basisu` 0.1.0 gives wrong colors there (the Lille tile's, up to 90 of
/// 255 away from its uncompressed pixels, where the reference transcoder stays within 1). ETC holds its colors exactly,
/// in half the memory of ASTC when it is opaque, and a GPU that reads ASTC reads ETC2 too, as one that reads BC7 reads
/// BC1
const fn target(formats: Formats, alpha: bool, etc1s: bool) -> TargetFormat {
    if formats.astc && !etc1s {
        TargetFormat::Astc4x4Rgba
    } else if formats.bptc && !etc1s {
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

/// The first bytes of a KTX2 file
const MAGIC: &[u8] = b"\xABKTX 20\xBB\r\n\x1A\n";
/// The supercompression of ETC1S images
const BASIS_LZ: usize = 1;
/// The supercompression of UASTC images by Zstandard
const ZSTANDARD: usize = 2;
/// Bytes of a 4 × 4 block of UASTC, the largest of the two source formats
const BLOCK_BYTES: usize = 16;

/// Checks what a KTX2 header announces before the transcoder allocates it (KTX 2.0, sections 3 and 4): one image of
/// levels within the file, each as large as its pixels make it
fn check(bytes: &[u8]) -> Result<(), String> {
    if bytes.get(..MAGIC.len()) != Some(MAGIC) {
        return Err("KTX2: not a KTX2 file".to_owned());
    }

    let u64_at = |at: usize| -> Result<usize, String> {
        let (low, high) = (u32_at(bytes, at)?, u32_at(bytes, at + 4)?);

        if high == 0 {
            Ok(low)
        } else {
            Err("KTX2: a size out of the file".to_owned())
        }
    };
    // A range of the file, its offset and its length at `at`
    let length_within = |at: usize| -> Result<usize, String> {
        let (offset, length) = (u64_at(at)?, u64_at(at + 8)?);

        offset
            .checked_add(length)
            .filter(|&end| end <= bytes.len())
            .map(|_| length)
            .ok_or_else(|| "KTX2: a range out of the file".to_owned())
    };
    let (width, height) = (u32_at(bytes, 20)?, u32_at(bytes, 24)?);
    let (layers, faces, levels) = (u32_at(bytes, 32)?, u32_at(bytes, 36)?, u32_at(bytes, 40)?);
    let supercompression = u32_at(bytes, 44)?;

    if layers > 1 || faces != 1 {
        return Err("KTX2: a single image expected".to_owned());
    }
    if u32_at(bytes, 48)?
        .checked_add(u32_at(bytes, 52)?)
        .is_none_or(|end| end > bytes.len())
    {
        return Err("KTX2: a range out of the file".to_owned());
    }

    let global_data = length_within(64)?;

    // The codebooks' and the tables' lengths, after the endpoints' and the selectors' counts
    if supercompression == BASIS_LZ {
        let at = u64_at(64)?;
        let parts = [4, 8, 12]
            .iter()
            .try_fold(20_usize, |sum, part| sum.checked_add(u32_at(bytes, at + part).ok()?));

        if parts.is_none_or(|parts| parts > global_data) {
            return Err("KTX2: tables out of the file".to_owned());
        }
    }
    for level in 0..levels {
        let at = 80 + level * 24;

        length_within(at)?;

        let blocks = |side: usize| side.checked_shr(level as u32).unwrap_or(0).max(1).div_ceil(4);
        let size = bounds::decoded_size(&[blocks(width), blocks(height), BLOCK_BYTES])?;

        if supercompression == ZSTANDARD && u64_at(at + 16)? != size {
            return Err("KTX2: a level of the wrong size".to_owned());
        }
    }

    Ok(())
}

/// A KTX2 image transcoded for a GPU of `formats`
///
/// # Errors
///
/// Not a Basis Universal KTX2 file, one of several images (layers, faces) or larger than `bounds` allows, or one that
/// cannot be transcoded
pub fn transcode(bytes: &[u8], formats: Formats) -> Result<Transcoded, String> {
    let ktx2 = |e: basisu::Error| format!("KTX2: {e:?}");

    check(bytes)?;

    let file = basisu::Transcoder::new(bytes).map_err(ktx2)?;
    let whole_blocks = file
        .image_level_info(0)
        .is_ok_and(|image| image.width.is_multiple_of(4) && image.height.is_multiple_of(4));
    // WebGPU takes an image compressed by blocks of 4 × 4 only with sides that are multiples of 4
    // (`KHR_texture_basisu` asks for them too): another one uncompressed
    let format = if whole_blocks {
        // Only ETC1S images are supercompressed by BasisLZ (KTX 2.0, `supercompressionScheme`)
        let etc1s = u32_at(bytes, 44)? == BASIS_LZ;

        target(formats, file.has_alpha(), etc1s)
    } else {
        TargetFormat::Rgba32
    };
    let levels = (0..file.level_count())
        .map(|level| {
            let info = file.image_level_info(level).map_err(ktx2)?;

            // Four bytes a pixel uncompressed, one at most in a block format
            if format == TargetFormat::Rgba32 {
                bounds::decoded_size(&[info.width as usize, info.height as usize, 4])?;
            }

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
