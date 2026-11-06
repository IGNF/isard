//! The GPU of a canvas: the device, its queue, the canvas's surface and its configuration, through WebGPU or
//! `wgpu`'s WebGL2 fallback

use wasm_bindgen::JsValue;

/// A device drawing on a canvas
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    /// The frame's depth and stencil, the canvas's size
    pub depth: wgpu::TextureView,
    /// "browserwebgpu" or "gl"
    pub backend: String,
    /// Half floats can be drawn into, blended and filtered (a network's halo summed as a heat map)
    pub float_targets: bool,
    /// Samples a pixel of the frame (4 multisampled, 1 not), and the multisampled color resolved into the canvas
    pub samples: u32,
    pub msaa: Option<wgpu::TextureView>,
}

/// A JavaScript error of any error
pub fn js(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}

/// Copies an image (a bitmap, a video's frame) into `destination`, as `Queue::copy_external_image_to_texture`
///
/// Through WebGL2, `wgpu` leaves the layout of the last texture written from a buffer to the context
/// (`UNPACK_ROW_LENGTH`, `UNPACK_IMAGE_HEIGHT`: that write's width and height) and copies an image without setting it
/// again: Firefox applies it to the image and refuses the copy when it is smaller than the image, the texture keeping
/// what it held (a tile missing, another tile's in its place; #288). The copy's first row written first, as wide as
/// the image and laid out as high, gives the context the image's layout; the image covers it.
pub fn copy_external_image(
    queue: &wgpu::Queue,
    source: &wgpu::CopyExternalImageSourceInfo,
    destination: wgpu::CopyExternalImageDestInfo<&wgpu::Texture>,
    size: wgpu::Extent3d,
) {
    if cfg!(feature = "webgl") {
        let texel = destination.texture.format().block_copy_size(None).unwrap_or(4);

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: destination.texture,
                mip_level: destination.mip_level,
                origin: destination.origin,
                aspect: destination.aspect,
            },
            &vec![0; (size.width * texel) as usize],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: None,
                rows_per_image: Some(size.height),
            },
            wgpu::Extent3d {
                width: size.width,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }

    queue.copy_external_image_to_texture(source, destination, size);
}

impl Gpu {
    /// The device of `canvas`: through WebGPU, or through WebGL2 in a module built with the `webgl` feature
    ///
    /// # Errors
    ///
    /// No adapter (the browser has neither), or the device or the surface refused
    pub async fn new(canvas: web_sys::HtmlCanvasElement, antialias: bool) -> Result<Self, JsValue> {
        let (width, height) = (canvas.width().max(1), canvas.height().max(1));
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();

        descriptor.backends = if cfg!(feature = "webgl") {
            wgpu::Backends::GL
        } else {
            wgpu::Backends::BROWSER_WEBGPU
        };

        let instance = wgpu::Instance::new(descriptor);
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(js)?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(js)?;
        let backend = format!("{:?}", adapter.get_info().backend).to_lowercase();
        let half_floats = adapter.get_texture_format_features(wgpu::TextureFormat::Rgba16Float);
        let float_targets = half_floats
            .allowed_usages
            .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
            && half_floats
                .flags
                .contains(wgpu::TextureFormatFeatureFlags::BLENDABLE | wgpu::TextureFormatFeatureFlags::FILTERABLE);
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                // The compressed formats the adapter has: the KTX2 textures of 3D Tiles transcoded to one of them
                // and timestamps (`setGpuTiming`, off until asked for)
                required_features: adapter.features()
                    & (wgpu::Features::TEXTURE_COMPRESSION_BC
                        | wgpu::Features::TEXTURE_COMPRESSION_ETC2
                        | wgpu::Features::TEXTURE_COMPRESSION_ASTC
                        | wgpu::Features::TIMESTAMP_QUERY),
                // WebGPU's storage buffers and compute too (the projection of the 3D Tiles' splats)
                required_limits: if cfg!(feature = "webgl") {
                    wgpu::Limits::downlevel_webgl2_defaults()
                } else {
                    wgpu::Limits::downlevel_defaults()
                }
                .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(js)?;
        // An error of the GPU (a page's shader that does not compile, a misuse) reported, never a panic
        device.on_uncaptured_error(std::sync::Arc::new(|error| {
            web_sys::console::error_1(&format!("isard: {error}").into());
        }));

        let capabilities = surface.get_capabilities(&adapter);
        // Colors written as they are (no sRGB view), as the WebGL2 engine's canvas
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| capabilities.formats.first().copied())
            .ok_or("the canvas has no format")?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: capabilities
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };

        surface.configure(&device, &config);

        // Multisampled where the canvas's format and the depth's take 4 samples
        let four = |format| {
            adapter
                .get_texture_format_features(format)
                .flags
                .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4)
        };
        let samples = if antialias && four(format) && four(DEPTH) { 4 } else { 1 };

        Ok(Self {
            depth: depth_target(&device, (width, height), samples),
            msaa: msaa_target(&device, &config, samples),
            samples,
            device,
            queue,
            surface,
            config,
            backend,
            float_targets,
        })
    }

    /// The canvas's size in device pixels, the surface configured again when it changed
    pub fn resize(&mut self, width: u32, height: u32) {
        if (width, height) != (self.config.width, self.config.height) && width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.depth = depth_target(&self.device, (width, height), self.samples);
            self.msaa = msaa_target(&self.device, &self.config, self.samples);
        }
    }
}

/// The format of the frame's depth and stencil
pub const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

/// The frame's multisampled color at the canvas's size, None without multisampling
fn msaa_target(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration, samples: u32) -> Option<wgpu::TextureView> {
    (samples > 1).then(|| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("msaa"),
                size: wgpu::Extent3d {
                    width: config.width,
                    height: config.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format: config.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default())
    })
}

/// The frame's depth and stencil at a size
fn depth_target(device: &wgpu::Device, (width, height): (u32, u32), samples: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}
