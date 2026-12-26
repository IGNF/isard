//! An image of a 3D tile or a model as the page's decoding workers prepared it, or as the browser decoded it: an
//! `ImageBitmap`, copied and mipmapped on the GPU, or a texture compressed or transcoded (`CompressedTexture`), taken
//! as it is

use isard_graphic_engine::renderer::images::{self, MeshImage, MeshImages};
use isard_rhi::memory::{BlockFormat, Gpu, Image, ImageLevel, ImageSource};
use wasm_bindgen::{JsCast, JsValue};

/// An image prepared by the page; its bitmap closed once dropped (it lives outside the module's memory)
pub struct PreparedImage(pub JsValue);

impl Drop for PreparedImage {
    fn drop(&mut self) {
        if let Some(bitmap) = self.0.dyn_ref::<web_sys::ImageBitmap>() {
            bitmap.close();
        }
    }
}

impl MeshImage for PreparedImage {
    /// The page's workers compress, not this thread: `compress` was theirs
    fn upload(&self, gpu: &dyn Gpu, _compress: bool) -> Result<(Image, usize), String> {
        match self.0.dyn_ref::<web_sys::ImageBitmap>() {
            Some(bitmap) => bitmap_image(gpu, bitmap),
            None => compressed_image(gpu, &self.0),
        }
    }
}

/// The images a worker prepared for a mesh (one per image its primitives name, `null` for one that could not be read)
pub fn prepared_images(images: &js_sys::Array) -> MeshImages {
    images
        .iter()
        .map(|image| image.is_object().then(|| Box::new(PreparedImage(image)) as _))
        .collect()
}

/// A bitmap made a mipmapped image of the GPU's memory (no shimmering when the mesh is seen from afar), and its bytes
/// there
fn bitmap_image(gpu: &dyn Gpu, bitmap: &web_sys::ImageBitmap) -> Result<(Image, usize), String> {
    let (width, height) = (bitmap.width(), bitmap.height());
    let image = gpu.picture((width, height), true)?;

    gpu.copy_image(ImageSource::Bitmap(bitmap), &image, 0)?;

    // RGBA8, its mipmaps a third more
    Ok((image, (width * height) as usize * 4 * 4 / 3))
}

/// The format of a WebGL internal format the KTX2 module transcodes to (`bindings/tiles3d`'s `gl_format`: RGBA8, BC1,
/// BC3, BC7, ETC2 RGB, ETC2 RGBA, ASTC 4×4)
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

/// A `CompressedTexture` (its `format`, its `levels` from the largest) made an image of the GPU's memory, its levels as
/// they are, and its bytes there
fn compressed_image(gpu: &dyn Gpu, texture: &JsValue) -> Result<(Image, usize), String> {
    let number = |target: &JsValue, key: &str| {
        crate::js::get(target, key)
            .as_f64()
            .ok_or_else(|| format!("a compressed texture without its {key}"))
    };
    let gl = number(texture, "format")? as u32;
    let format = block_format_of(gl).ok_or_else(|| format!("a compressed texture of an unknown format ({gl:#x})"))?;
    let levels = js_sys::Array::from(&crate::js::get(texture, "levels"))
        .iter()
        .map(|level| {
            let data: js_sys::Uint8Array = crate::js::get(&level, "data")
                .dyn_into()
                .map_err(|_| "a compressed texture without its data".to_owned())?;

            Ok((
                (number(&level, "width")? as u32, number(&level, "height")? as u32),
                data.to_vec(),
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let given: Vec<ImageLevel<'_>> = levels
        .iter()
        .map(|(size, data)| ImageLevel { size: *size, data })
        .collect();

    images::compressed(gpu, format, &given)
}
