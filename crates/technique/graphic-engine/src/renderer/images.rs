//! A decoded mesh's images made images of the GPU's memory, as the page's decoding workers make them: a KTX2 (Basis
//! Universal) image transcoded to the best format the GPU reads (`ktx2`, feature `ktx2`: `formats::ktx2`), an image
//! given whole with its levels (`compressed`: one a worker transcoded), an opaque image compressed in BC1 or ETC1 when
//! asked (`decoded`, by `formats::texture::compress`: a 3D Tiles layer's photomesh), else RGBA8 mipmapped. The same in
//! every backend: a tile shows alike in wgpu's and Metal's. Each with its bytes in the GPU's memory, which the mesh
//! counts (`meshes::UploadedMesh::add_texture`).

use crate::formats::texture;
use isard_rhi::memory::{BlockFormat, Gpu, Image, ImageLevel};

/// An image of `format` given whole, its `levels` from the largest (a KTX2 image a worker transcoded); and its bytes
/// there
///
/// # Errors
///
/// When the GPU does not read `format`, the levels do not make a mip chain, or the image passes the GPU's largest
pub fn compressed(gpu: &dyn Gpu, format: BlockFormat, levels: &[ImageLevel<'_>]) -> Result<(Image, usize), String> {
    Ok((
        gpu.compressed(format, levels)?,
        levels.iter().map(|level| level.data.len()).sum(),
    ))
}

/// Levels made here (compressed, transcoded) as the GPU takes them
fn given(levels: &[texture::Level]) -> Vec<ImageLevel<'_>> {
    levels
        .iter()
        .map(|level| ImageLevel {
            size: (level.width, level.height),
            data: &level.data,
        })
        .collect()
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
        return compressed(gpu, format, &given(&levels));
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
#[cfg(feature = "ktx2")]
pub fn ktx2(gpu: &dyn Gpu, bytes: &[u8]) -> Result<(Image, usize), String> {
    use crate::formats::ktx2::{Formats, transcode};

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

    compressed(gpu, transcoded.format, &given(&transcoded.levels))
}
