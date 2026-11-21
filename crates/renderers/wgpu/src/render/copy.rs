//! A decoded image of the host (`isard_engine::host::Image`) copied into a texture: the browser's `ImageBitmap` by
//! `copyExternalImageToTexture`, natively its pixels written. The renderer's, the host knowing no GPU

/// An image of the host copied into a texture
pub trait CopyImage {
    /// Copies it into `destination`, `size` of it, straight alpha
    fn copy_into(&self, queue: &wgpu::Queue, destination: wgpu::TexelCopyTextureInfo, size: wgpu::Extent3d);
}

#[cfg(target_arch = "wasm32")]
impl CopyImage for web_sys::ImageBitmap {
    fn copy_into(&self, queue: &wgpu::Queue, destination: wgpu::TexelCopyTextureInfo, size: wgpu::Extent3d) {
        queue.copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo {
                source: wgpu::ExternalImageSource::ImageBitmap(self.clone()),
                origin: wgpu::Origin2d::ZERO,
                flip_y: false,
            },
            wgpu::CopyExternalImageDestInfo {
                texture: destination.texture,
                mip_level: destination.mip_level,
                origin: destination.origin,
                aspect: destination.aspect,
                color_space: wgpu::PredefinedColorSpace::Srgb,
                // Straight alpha, as decoded: the shaders blend it
                premultiplied_alpha: false,
            },
            size,
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl CopyImage for crate::host::native::Image {
    fn copy_into(&self, queue: &wgpu::Queue, destination: wgpu::TexelCopyTextureInfo, size: wgpu::Extent3d) {
        let (width, height) = crate::host::DecodedImage::size(self);

        queue.write_texture(
            destination,
            self.pixels(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            size,
        );
    }
}
