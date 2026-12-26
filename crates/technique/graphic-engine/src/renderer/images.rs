//! A decoded mesh's images made images of the GPU's memory, as the page's decoding workers make them: a KTX2 (Basis
//! Universal) image transcoded to the best format the GPU reads (`ktx2`, feature `ktx2`: `formats::ktx2`), an image
//! given whole with its levels (`compressed`: one a worker transcoded), an opaque image compressed in BC1 or ETC1 when
//! asked (`decoded`, by `formats::texture::compress`), else RGBA8 mipmapped. The same in
//! every backend: a tile shows alike in wgpu's and Metal's. Each with its bytes in the GPU's memory, which the mesh
//! counts (`meshes::UploadedMesh::add_texture`).

use crate::formats::texture;
use isard_rhi::memory::{BlockFormat, Gpu, Image, ImageLevel};
use std::rc::Rc;

/// An image of a mesh as its platform holds it once read (the browser's bitmap or a texture its workers compressed,
/// natively pixels or a KTX2 file), to be made an image of the GPU's memory. What it holds outside the module's memory
/// is freed as it is dropped
pub trait MeshImage {
    /// It made an image of `gpu`'s memory, and its bytes there; `compress`: compressed there when it is opaque and not
    /// compressed yet, where the platform compresses on this thread
    ///
    /// # Errors
    ///
    /// The GPU cannot make it
    fn upload(&self, gpu: &dyn Gpu, compress: bool) -> Result<(Image, usize), String>;
}

/// The images of a mesh, one per image its primitives name, none where one could not be read
pub type MeshImages = Vec<Option<Box<dyn MeshImage>>>;

/// How the application decodes a mesh's images: each its bytes and media type, all given at once to the function, now or
/// later
pub type DecodeImages = Rc<dyn Fn(Vec<(Rc<[u8]>, String)>, Box<dyn FnOnce(MeshImages)>)>;

/// A mesh's images made images of `gpu`'s memory with their bytes there, as the mesh takes them
/// (`meshes::UploadedMesh`): none for one that could not be read, or that the GPU cannot make (`failed` told why)
pub fn upload_images(
    gpu: &dyn Gpu,
    images: MeshImages,
    compress: bool,
    failed: impl Fn(&str),
) -> Vec<Option<(Image, usize)>> {
    images
        .into_iter()
        .map(|image| image?.upload(gpu, compress).inspect_err(|e| failed(e)).ok())
        .collect()
}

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

/// The format the GPU reads an image in that Basis Universal transcoded to `target` (`formats::ktx2`)
///
/// # Errors
///
/// A format `formats::ktx2` transcodes nothing to
#[cfg(feature = "ktx2")]
pub fn block_format(target: basisu::TargetFormat) -> Result<BlockFormat, String> {
    use basisu::TargetFormat;

    match target {
        TargetFormat::Astc4x4Rgba => Ok(BlockFormat::Astc4x4),
        TargetFormat::Bc7Rgba => Ok(BlockFormat::Bc7),
        TargetFormat::Etc2Rgba => Ok(BlockFormat::Etc2Rgba),
        // ETC1 is read as ETC2
        TargetFormat::Etc1Rgb => Ok(BlockFormat::Etc2Rgb),
        TargetFormat::Bc3Rgba => Ok(BlockFormat::Bc3),
        TargetFormat::Bc1Rgb => Ok(BlockFormat::Bc1),
        TargetFormat::Rgba32 => Ok(BlockFormat::Rgba8),
        other => Err(format!("KTX2: no block format of the GPU for {other:?}")),
    }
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

    compressed(gpu, block_format(transcoded.format)?, &given(&transcoded.levels))
}
