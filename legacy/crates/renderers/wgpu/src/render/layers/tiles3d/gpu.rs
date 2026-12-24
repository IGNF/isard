//! The tiles of a 3D Tiles layer in the GPU's memory: their meshes made by the engine
//! (`isard_engine::tiles3d::tile_content`, into `isard_graphic_engine::renderer::tiles3d::Tile`) with their images as
//! the page's decoding workers prepared them: bitmaps copied, mipmapped on the GPU (closed once the uploads are
//! submitted, a copy from one runs then), textures compressed or transcoded (KTX2: compressed where the GPU takes the
//! format). What fails is dropped with the mesh, which frees it

#[cfg(target_arch = "wasm32")]
use super::Images;
#[cfg(target_arch = "wasm32")]
use isard_graphic_engine::renderer::images;
#[cfg(target_arch = "wasm32")]
use isard_layers::city::tiles3d::content::Mesh;
#[cfg(target_arch = "wasm32")]
use isard_rhi::memory::{BlockFormat, Image, ImageLevel};
#[cfg(target_arch = "wasm32")]
use isard_rhi::wgpu::memory::Memory;
#[cfg(target_arch = "wasm32")]
use isard_rhi::wgpu::mips::Mips;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::{JsCast, JsValue};

/// A tile's content in the GPU's memory (`isard_engine::tiles3d::TileContent`)
pub type GpuMesh = isard_engine::tiles3d::TileContent;

/// What the browser's uploads need: the GPU's memory, the device and queue, the pipelines' mipmaps, the frame's
/// encoder (the mipmaps' passes, submitted after the uploads), the bitmaps copied (closed after the submission)
#[cfg(target_arch = "wasm32")]
pub struct Upload<'a> {
    pub memory: &'a Memory,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub mips: &'a Mips,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub copied: &'a mut Vec<web_sys::ImageBitmap>,
}

#[cfg(not(target_arch = "wasm32"))]
pub use isard_engine::tiles3d::{TileImage, tile_image};

/// A texture's view, as the GPU's memory keeps it
#[cfg(target_arch = "wasm32")]
fn view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Uploads a tile decoded by its task, with the images a worker prepared for it (one per `Mesh::images`: a texture
/// each, shared by the primitives using it); drawn at rest
#[cfg(target_arch = "wasm32")]
pub fn upload(up: &mut Upload, mesh: &Mesh, images: Images, frame: u64) -> GpuMesh {
    let images = images.into_iter().map(|image| prepared_image(up, image?)).collect();

    isard_engine::tiles3d::tile_content(up.memory, mesh, images, frame)
}

/// An image a worker prepared made an image of the GPU's memory, and its bytes there: an `ImageBitmap` copied (and
/// mipmapped), or a `CompressedTexture` (compressed or transcoded) as it is; None (drawn untextured) for one the GPU
/// cannot make, said
#[cfg(target_arch = "wasm32")]
pub fn prepared_image(up: &mut Upload, image: JsValue) -> Option<(Image, usize)> {
    match image.dyn_into::<web_sys::ImageBitmap>() {
        Ok(bitmap) => bitmap_image(up, bitmap),
        Err(texture) => transcoded_image(up, &texture)
            .inspect_err(|e| crate::host::warn(&format!("3D Tiles: a texture not read: {e:?}")))
            .ok()
            .flatten(),
    }
}

/// An image the browser decoded made a mipmapped texture of the GPU's memory, and its bytes there (the bitmap closed
/// after the submission)
#[cfg(target_arch = "wasm32")]
#[expect(
    clippy::unnecessary_wraps,
    reason = "as natively, where an image the GPU cannot make is none"
)]
pub fn bitmap_image(up: &mut Upload, bitmap: web_sys::ImageBitmap) -> Option<(Image, usize)> {
    let (texture, bytes) = bitmap_texture(up, bitmap);

    Some((up.memory.keep_view(view(&texture)), bytes))
}

/// A mipmapped texture of a decoded image (no shimmering when the mesh is seen from afar), and its GPU size; the
/// bitmap closed after the submission
#[cfg(target_arch = "wasm32")]
fn bitmap_texture(up: &mut Upload, bitmap: web_sys::ImageBitmap) -> (wgpu::Texture, usize) {
    let size = wgpu::Extent3d {
        width: bitmap.width().max(1),
        height: bitmap.height().max(1),
        depth_or_array_layers: 1,
    };
    let texture = up.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("3d tiles image"),
        size,
        mip_level_count: size.max_mips(wgpu::TextureDimension::D2),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: Mips::FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::STORAGE_BINDING,
        view_formats: &[],
    });

    up.queue.copy_external_image_to_texture(
        &wgpu::CopyExternalImageSourceInfo {
            source: wgpu::ExternalImageSource::ImageBitmap(bitmap.clone()),
            origin: wgpu::Origin2d::ZERO,
            flip_y: false,
        },
        wgpu::CopyExternalImageDestInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
            color_space: wgpu::PredefinedColorSpace::Srgb,
            premultiplied_alpha: false,
        },
        size,
    );
    up.mips.generate(up.device, up.encoder, (&texture, &[0]));
    up.copied.push(bitmap);

    // RGBA8, its mipmaps a third more
    let bytes = (size.width * size.height) as usize * 4 * 4 / 3;

    (texture, bytes)
}

/// The format of a WebGL internal format the KTX2 module transcodes to (`bindings/tiles3d`'s `gl_format`: RGBA8, BC1,
/// BC3, BC7, ETC2 RGB, ETC2 RGBA, ASTC 4×4)
#[cfg(target_arch = "wasm32")]
const fn block_format_of(gl: u32) -> Option<BlockFormat> {
    Some(match gl {
        0x8058 => BlockFormat::Rgba8,
        0x83f0 => BlockFormat::Bc1,
        0x83f3 => BlockFormat::Bc3,
        0x8e8c => BlockFormat::Bc7,
        0x9274 => BlockFormat::Etc2Rgb,
        0x9278 => BlockFormat::Etc2Rgba,
        0x93b0 => BlockFormat::Astc4x4,
        _ => return None,
    })
}

/// An image a worker transcoded (KTX2) made an image of the GPU's memory, its mip levels as they are, and its bytes
/// there; None (drawn untextured) if the GPU does not read its format or its levels do not make one
#[cfg(target_arch = "wasm32")]
pub fn transcoded_image(up: &Upload, texture: &JsValue) -> Result<Option<(Image, usize)>, JsValue> {
    let get = |target: &JsValue, key: &str| js_sys::Reflect::get(target, &JsValue::from_str(key));
    let gl = get(texture, "format")?
        .as_f64()
        .ok_or("compressed texture without format")? as u32;
    let Some(format) = block_format_of(gl) else {
        return Ok(None);
    };
    let mut levels = Vec::new();

    for info in get(texture, "levels")?.dyn_into::<js_sys::Array>()?.iter() {
        let side = |key| {
            get(&info, key)
                .ok()
                .and_then(|v| v.as_f64())
                .ok_or("a texture level without its size")
        };
        let data: js_sys::Uint8Array = get(&info, "data")?.dyn_into()?;

        levels.push(((side("width")? as u32, side("height")? as u32), data.to_vec()));
    }

    let given: Vec<ImageLevel<'_>> = levels
        .iter()
        .map(|(size, data)| ImageLevel { size: *size, data })
        .collect();

    Ok(images::compressed(up.memory, format, &given).ok())
}
