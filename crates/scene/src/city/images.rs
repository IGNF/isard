//! A 3D tile's or a model's image made an image of the GPU's memory, as the page's decoding workers make it: a KTX2
//! (Basis Universal) image transcoded to the best format the GPU reads (feature `basis`, `tiles3d::texture::ktx2`), an
//! opaque image compressed in BC1 or ETC1 when asked (`tiles3d::texture::compress`: a 3D Tiles layer's photomesh), else
//! RGBA8 mipmapped. The same in every backend: a tile shows alike in wgpu's and Metal's.

use isard_core::draw::gpu::{BlockFormat, Gpu, Image, ImageLevel};

/// An image given whole, its levels made here
fn compressed(
    gpu: &dyn Gpu,
    format: BlockFormat,
    levels: &[tiles3d::texture::Level],
) -> Result<(Image, usize), String> {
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
        Some((tiles3d::texture::Block::Bc1, BlockFormat::Bc1))
    } else if formats.etc {
        Some((tiles3d::texture::Block::Etc1, BlockFormat::Etc2Rgb))
    } else {
        None
    };

    if compress
        && let Some((block, format)) = block
        && let Some(levels) = tiles3d::texture::compress(rgba, width, height, block)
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
    let formats = gpu.block_formats();
    let transcoded = tiles3d::texture::ktx2::transcode(
        bytes,
        tiles3d::texture::ktx2::Formats {
            astc: formats.astc,
            bptc: formats.bptc,
            etc: formats.etc,
            s3tc: formats.s3tc,
        },
    )?;
    let format = BlockFormat::of_gl(transcoded.format).ok_or("KTX2: a format of no image")?;

    compressed(gpu, format, &transcoded.levels)
}
