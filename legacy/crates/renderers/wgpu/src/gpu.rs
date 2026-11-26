//! The GPU of a map: the device, its queue, the frame's target and its configuration: a canvas (WebGPU or `wgpu`'s
//! WebGL2 fallback), a window, or a texture of its own (headless)

/// What the frame is drawn into
pub enum Target {
    /// A canvas or a window, presented after each frame
    Surface(wgpu::Surface<'static>),
    /// A texture of the engine's own (headless), its pixels read back (`host::native::Headless`)
    Texture(wgpu::Texture),
}

/// The frame's color in the target: presented once drawn when it is a surface's
pub struct FrameTexture {
    pub view: wgpu::TextureView,
    surface: Option<wgpu::SurfaceTexture>,
}

impl FrameTexture {
    /// Shows the frame drawn, on a surface
    pub fn present(self, queue: &wgpu::Queue) {
        if let Some(texture) = self.surface {
            queue.present(texture);
        }
    }
}

/// A device and what it draws into
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub target: Target,
    /// The target's format and size
    pub config: wgpu::SurfaceConfiguration,
    /// The frame's size (device pixels): the target's, or an immersive session's eye's (`resize_frame`)
    size: (u32, u32),
    /// The frame's depth and stencil, at its size
    pub depth: wgpu::TextureView,
    /// The adapter's backend: "browserwebgpu", "gl", "vulkan", "metal", "dx12"
    pub backend: String,
    /// Half floats can be drawn into, blended and filtered (a network's halo summed as a heat map)
    pub float_targets: bool,
    /// Samples a pixel of the frame (4 multisampled, 1 not), and the multisampled color resolved into the target
    pub samples: u32,
    pub msaa: Option<wgpu::TextureView>,
}

/// The format of a headless target: its pixels read back as they are
pub const HEADLESS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

impl Gpu {
    /// The device of `instance` drawing into `surface` (a canvas, a window), or headless into a texture of its own,
    /// `size` device pixels; `limits`: those it asks for (the WebGL2 fallback's are lower)
    ///
    /// # Errors
    ///
    /// No adapter, or the device or the surface refused
    pub async fn new(
        instance: &wgpu::Instance,
        surface: Option<wgpu::Surface<'static>>,
        (width, height): (u32, u32),
        (antialias, limits): (bool, wgpu::Limits),
    ) -> Result<Self, String> {
        let (width, height) = (width.max(1), height.max(1));
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: surface.as_ref(),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| e.to_string())?;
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
                required_limits: limits.using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
        // An error of the GPU (a page's shader that does not compile, a misuse) reported, never a panic
        device.on_uncaptured_error(std::sync::Arc::new(|error| {
            crate::host::error(&format!("isard: {error}"));
        }));

        let (target, format, alpha_mode) = match surface {
            Some(surface) => {
                let capabilities = surface.get_capabilities(&adapter);
                // Colors written as they are (no sRGB view), as the WebGL2 engine's canvas
                let format = capabilities
                    .formats
                    .iter()
                    .copied()
                    .find(|f| !f.is_srgb())
                    .or_else(|| capabilities.formats.first().copied())
                    .ok_or("the canvas has no format")?;
                let alpha_mode = capabilities
                    .alpha_modes
                    .first()
                    .copied()
                    .unwrap_or(wgpu::CompositeAlphaMode::Auto);

                (Target::Surface(surface), format, alpha_mode)
            }
            None => (
                Target::Texture(headless_target(&device, (width, height))),
                HEADLESS_FORMAT,
                wgpu::CompositeAlphaMode::Auto,
            ),
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };

        if let Target::Surface(surface) = &target {
            surface.configure(&device, &config);
        }

        // Multisampled where the target's format and the depth's take 4 samples
        let four = |format| {
            adapter
                .get_texture_format_features(format)
                .flags
                .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4)
        };
        let samples = if antialias && four(format) && four(DEPTH) { 4 } else { 1 };

        Ok(Self {
            size: (width, height),
            depth: depth_target(&device, (width, height), samples),
            msaa: msaa_target(&device, (config.format, (width, height)), samples),
            samples,
            device,
            queue,
            target,
            config,
            backend,
            float_targets,
        })
    }

    /// The target's size in device pixels, configured again when it changed
    pub fn resize(&mut self, width: u32, height: u32) {
        self.resize_surface((width, height));
        self.resize_frame((width, height));
    }

    /// The target at `size`, the frame's targets left as they are: an immersive session's layer drawn into it
    pub fn resize_surface(&mut self, (width, height): (u32, u32)) {
        if (width, height) != (self.config.width, self.config.height) && width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            match &mut self.target {
                Target::Surface(surface) => surface.configure(&self.device, &self.config),
                Target::Texture(texture) => *texture = headless_target(&self.device, (width, height)),
            }
        }
    }

    /// The frame's targets (its depth, its samples) at `size`, the target left as it is: an immersive session's eye
    /// drawn into a texture of its own
    pub fn resize_frame(&mut self, size: (u32, u32)) {
        if size != self.size && size.0 > 0 && size.1 > 0 {
            self.size = size;
            self.depth = depth_target(&self.device, size, self.samples);
            self.msaa = msaa_target(&self.device, (self.config.format, size), self.samples);
        }
    }

    /// The frame's size (device pixels)
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The target's texture to draw a frame into; None when the surface has none to give (lost, hidden)
    pub fn frame_texture(&self) -> Option<FrameTexture> {
        match &self.target {
            Target::Surface(surface) => match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(texture) | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => {
                    Some(FrameTexture {
                        view: texture.texture.create_view(&wgpu::TextureViewDescriptor::default()),
                        surface: Some(texture),
                    })
                }
                _ => None,
            },
            Target::Texture(texture) => Some(FrameTexture {
                view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
                surface: None,
            }),
        }
    }
}

/// Runs `make`, which creates GPU objects, and returns the exception the browser's WebGPU threw instead of letting it
/// through.
///
/// A WebGPU call throws at once when the browser cannot read its descriptor (a `TypeError`: Firefox 146 refused a
/// missing group in a pipeline layout). wgpu does not catch it, and with `panic = "abort"` a JavaScript exception
/// crosses Rust without running destructors: the export that made the call never releases its borrow of `Engine`, and
/// every later call fails with "recursive use of an object". `Function::call0` catches, so the exception comes back
/// as an `Err` that the export returns once its borrow is released. What `make` held when the exception was thrown
/// is leaked; a `OnceCell` whose initialization was interrupted stays empty and is tried again.
///
/// Errors the GPU finds later (validation, out of memory) do not throw: they go to `on_uncaptured_error`.
#[cfg(target_arch = "wasm32")]
pub(crate) fn catching<T>(make: impl FnOnce() -> T) -> Result<T, crate::host::Error> {
    use wasm_bindgen::JsCast;

    let mut make = Some(make);
    let mut value = None;
    let mut run = || value = make.take().map(|make| make());
    let call = wasm_bindgen::closure::ScopedClosure::<dyn FnMut()>::borrow_mut_aborting(&mut run);

    call.as_ref()
        .unchecked_ref::<js_sys::Function>()
        .call0(&wasm_bindgen::JsValue::NULL)?;
    drop(call);

    Ok(value.expect("call0 returned normally, so the closure ran to its end"))
}

/// Runs `make`: natively, wgpu reports its errors without throwing
#[cfg(not(target_arch = "wasm32"))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the same call as the browser's, which may throw"
)]
pub(crate) fn catching<T>(make: impl FnOnce() -> T) -> Result<T, crate::host::Error> {
    Ok(make())
}

/// A headless target at a size: drawn into, its pixels copied out
fn headless_target(device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("headless"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: HEADLESS_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// The format of the frame's depth and stencil
pub const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

/// The frame's multisampled color at the target's size, None without multisampling
fn msaa_target(
    device: &wgpu::Device,
    (format, (width, height)): (wgpu::TextureFormat, (u32, u32)),
    samples: u32,
) -> Option<wgpu::TextureView> {
    (samples > 1).then(|| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("msaa"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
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
