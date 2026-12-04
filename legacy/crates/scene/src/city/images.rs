//! A 3D tile's or a model's image made an image of the GPU's memory, as the page's decoding workers make it: a KTX2
//! (Basis Universal) image transcoded to the best format the GPU reads (feature `basis`, `isard_graphic_engine::formats::ktx2`), an
//! opaque image compressed in BC1 or ETC1 when asked (`isard_graphic_engine::formats::texture::compress`: a 3D Tiles layer's photomesh), else
//! RGBA8 mipmapped. The same in every backend: a tile shows alike in wgpu's and Metal's.

use isard_graphic_engine::formats::texture;
use isard_rhi::memory::{BlockFormat, Gpu, Image, ImageLevel};

/// An image given whole, its levels made here
fn compressed(gpu: &dyn Gpu, format: BlockFormat, levels: &[texture::Level]) -> Result<(Image, usize), String> {
    let given: Vec<ImageLevel<'_>> = levels
        .iter()
        .map(|level| ImageLevel {
            size: (level.width, level.height),
            data: &level.data,
        })
        .collect();

    Ok((
        gpu.compressed(format, &given)?,
        levels.iter().map(|level| level.data.len()).sum(),
    ))
}

/// A decoded image (`rgba`, straight alpha, `size` texels) in `gpu`'s memory: compressed in BC1 (desktops) or else ETC1
/// (read as ETC2 RGB) when `compress` and it is opaque, its sides multiples of 4; else RGBA8 mipmapped. And its bytes
/// there
///
/// # Errors
///
/// When the GPU cannot make it
pub fn decoded(
    gpu: &dyn Gpu,
    rgba: &[u8],
    (width, height): (u32, u32),
    compress: bool,
) -> Result<(Image, usize), String> {
    let formats = gpu.block_formats();
    let block = if formats.s3tc {
        Some((texture::Block::Bc1, BlockFormat::Bc1))
    } else if formats.etc {
        Some((texture::Block::Etc1, BlockFormat::Etc2Rgb))
    } else {
        None
    };

    if compress
        && let Some((block, format)) = block
        && let Some(levels) = texture::compress(rgba, width, height, block)
    {
        return compressed(gpu, format, &levels);
    }

    // RGBA8, its mipmaps a third more
    Ok((
        gpu.image(rgba, (width, height), true)?,
        (width * height) as usize * 4 * 4 / 3,
    ))
}

/// A KTX2 image (`bytes`) in `gpu`'s memory, transcoded to the best format it reads, its levels as the file holds
/// them; and its bytes there
///
/// # Errors
///
/// Not a KTX2 file Basis Universal transcodes, or the GPU cannot make it
#[cfg(feature = "basis")]
pub fn ktx2(gpu: &dyn Gpu, bytes: &[u8]) -> Result<(Image, usize), String> {
    use isard_graphic_engine::formats::ktx2::{Format, Formats, transcode};

    let formats = gpu.block_formats();
    let transcoded = transcode(
        bytes,
        Formats {
            astc: formats.astc,
            bptc: formats.bptc,
            etc: formats.etc,
            s3tc: formats.s3tc,
        },
    )?;
    let format = match transcoded.format {
        Format::Astc4x4 => BlockFormat::Astc4x4,
        Format::Bc7 => BlockFormat::Bc7,
        Format::Etc2Rgba => BlockFormat::Etc2Rgba,
        Format::Etc2Rgb => BlockFormat::Etc2Rgb,
        Format::Bc3 => BlockFormat::Bc3,
        Format::Bc1 => BlockFormat::Bc1,
        Format::Rgba8 => BlockFormat::Rgba8,
    };

    compressed(gpu, format, &transcoded.levels)
}
