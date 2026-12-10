//! The images the page gives the projectors and the quads (`setProjectorImage`, `setQuadImage`): a video's frame or an
//! image bitmap copied into a texture of their own, its mipmaps made for a still image

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

/// Copies the page's image (a video's current frame, a canvas holding one, or an image bitmap) into `image`, made at its size (the device's
/// largest at most), made again when the size changes (a stream's resolution, another photo) or the kind: None if
/// there was none to copy, else whether the texture was made (the groups binding it to make again). An image bitmap, a
/// still image (a photo), gets its mipmaps (`mips`), seen from far without shimmering; a video's frames, copied at each
/// one, do not
pub(in crate::engine) fn copy_image(
    (gpu, mips): (
        &isard_rhi::wgpu::device::Device,
        &std::cell::OnceCell<std::rc::Rc<isard_rhi::wgpu::mips::Mips>>,
    ),
    image: &mut Option<(wgpu::Texture, wgpu::TextureView)>,
    source: &JsValue,
) -> Option<bool> {
    let (source, width, height, still) = if let Some(video) = source.dyn_ref::<web_sys::HtmlVideoElement>() {
        (
            wgpu::ExternalImageSource::HTMLVideoElement(video.clone()),
            video.video_width(),
            video.video_height(),
            false,
        )
    } else if let Some(canvas) = source.dyn_ref::<web_sys::HtmlCanvasElement>() {
        // A video's frame drawn into a canvas, where the device copies no video (Firefox's WebGPU)
        (
            wgpu::ExternalImageSource::HTMLCanvasElement(canvas.clone()),
            canvas.width(),
            canvas.height(),
            false,
        )
    } else {
        let bitmap = source.dyn_ref::<web_sys::ImageBitmap>()?;

        (
            wgpu::ExternalImageSource::ImageBitmap(bitmap.clone()),
            bitmap.width(),
            bitmap.height(),
            true,
        )
    };

    if width == 0 || height == 0 {
        return None;
    }

    let max = gpu.device.limits().max_texture_dimension_2d;
    let size = wgpu::Extent3d {
        width: width.min(max),
        height: height.min(max),
        depth_or_array_layers: 1,
    };

    if image
        .as_ref()
        .is_some_and(|(t, _)| t.size() != size || (t.mip_level_count() > 1) != still)
    {
        *image = None;
    }

    let made = image.is_none();
    let (texture, _) = image.get_or_insert_with(|| {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("projected image"),
            size,
            mip_level_count: if still {
                size.max_mips(wgpu::TextureDimension::D2)
            } else {
                1
            },
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        (texture, view)
    });

    gpu.queue.copy_external_image_to_texture(
        &wgpu::CopyExternalImageSourceInfo {
            source,
            origin: wgpu::Origin2d::ZERO,
            flip_y: false,
        },
        wgpu::CopyExternalImageDestInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
            color_space: wgpu::PredefinedColorSpace::Srgb,
            premultiplied_alpha: false,
        },
        size,
    );

    if texture.mip_level_count() > 1 {
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("mips") });

        mips.get_or_init(|| std::rc::Rc::new(isard_rhi::wgpu::mips::Mips::new(&gpu.device)))
            .generate(&gpu.device, &mut encoder, texture);
        gpu.queue.submit([encoder.finish()]);
    }

    Some(made)
}
