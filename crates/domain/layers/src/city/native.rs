//! The images of a 3D tile's or a model's file decoded natively, as the page's decoding workers make them in a
//! browser: on isard's decoding threads (`crate::xyz::native::set_images`), a KTX2 (Basis Universal) file transcoded
//! as it is uploaded.

use crate::xyz::native::decoding_threads;
use futures_util::future::join_all;
use isard_graphic_engine::renderer::images::{self, MeshImage, MeshImages};
use isard_rhi::memory::Gpu;
use isard_system::native::images::Image;
use isard_system::{DecodeSize, ImageDecode};
use std::rc::Rc;

/// An image of a 3D tile or a model, read: decoded by the threads (`set_images`), or a KTX2 (Basis Universal) file,
/// transcoded as it is uploaded
enum FileImage {
    Decoded(Image),
    Ktx2(Rc<[u8]>),
}

impl MeshImage for FileImage {
    /// As the page's decoding workers make it: a KTX2 image transcoded to the best format the GPU reads, an opaque one
    /// compressed in BC1 or ETC1 when `compress`, else RGBA8 mipmapped
    fn upload(&self, gpu: &dyn Gpu, compress: bool) -> Result<(isard_rhi::memory::Image, usize), String> {
        match self {
            Self::Ktx2(bytes) => images::ktx2(gpu, bytes),
            Self::Decoded(image) => images::decoded(gpu, image.pixels(), image.dimensions(), compress),
        }
    }
}

/// Reads a file's images (each its bytes and media type) on the decoding threads (`set_images`), side by side, given to
/// `done` once all are, none where one cannot be read (told in the console)
pub fn decode_images(encoded: Vec<(Rc<[u8]>, String)>, done: Box<dyn FnOnce(MeshImages)>) {
    isard_system::native::local::spawn(async move {
        let images = encoded.into_iter().map(|(bytes, mime)| async move {
            file_image(bytes, &mime)
                .await
                .inspect_err(|error| isard_system::platform::warn(&format!("An image of a 3D file not read: {error}")))
                .ok()
                .map(|image| Box::new(image) as _)
        });

        done(join_all(images).await);
    });
}

/// An image of a file (`bytes` of media type `mime`), at its own size, straight alpha
async fn file_image(bytes: Rc<[u8]>, mime: &str) -> Result<FileImage, String> {
    if mime == "image/ktx2" {
        return Ok(FileImage::Ktx2(bytes));
    }

    let decoded = decoding_threads()
        .ok_or("no decoding thread")?
        .decode(bytes.to_vec(), DecodeSize::Own)
        .await
        .map_err(|error| error.to_string())?;

    Ok(FileImage::Decoded(decoded.image))
}
