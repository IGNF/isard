//! A wgpu device and what it draws into: its queue, the frame's target and its configuration (a canvas in WebGPU, a
//! window, or a texture of its own, headless), the frame's depth and its samples.
//!
//! Systems level, wgpu's side: it knows no layer and no frame of the map.

use crate::memory::MAX_BUFFER_BYTES;

const _: () = assert!(wgpu::Limits::downlevel_defaults().max_buffer_size == MAX_BUFFER_BYTES as u64);

/// What the frame is drawn into
pub enum Target {
    /// A canvas or a window, presented after each frame
    Surface(wgpu::Surface<'static>),
    /// A texture of the engine's own (headless), its pixels read back (`Device::read_target`)
    Texture(wgpu::Texture),
}

/// The frame's color in the target: presented once drawn when it is a surface's
pub struct FrameTexture {
    /// Its view, drawn into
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
pub struct Device {
    /// The device: what makes the GPU's objects
    pub device: wgpu::Device,
    /// Its queue: what writes them and sends the frames
    pub queue: wgpu::Queue,
    /// What the frame is drawn into
    pub target: Target,
    /// The target's format and size
    pub config: wgpu::SurfaceConfiguration,
    /// The frame's size (device pixels): the target's, or an immersive session's eye's (`resize_frame`)
    size: (u32, u32),
    /// The frame's depth and stencil, at its size
    pub depth: wgpu::TextureView,
    /// The adapter's backend: "browserwebgpu", "vulkan", "metal", "dx12"
    pub backend: String,
    /// Half floats can be drawn into, blended and filtered (a network's halo summed as a heat map)
    pub float_targets: bool,
    /// Samples a pixel of the frame (4 multisampled, 1 not), and the multisampled color resolved into the target
    pub samples: u32,
    /// The frame's multisampled color, resolved into the target (none single sampled)
    pub msaa: Option<wgpu::TextureView>,
}

/// The format of a headless target: its pixels read back as they are
pub const HEADLESS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

impl Device {
    /// The device of `instance` drawing into `surface` (a canvas, a window), or headless into a texture of its own,
    /// `size` device pixels; `limits`: those it asks for; `report`: what is told of an error the GPU finds later (a
    /// page's shader that does not compile, a misuse), never a panic
    ///
    /// # Errors
    ///
    /// No adapter, or the device or the surface refused
    pub async fn new(
        instance: &wgpu::Instance,
        surface: Option<wgpu::Surface<'static>>,
        (width, height): (u32, u32),
        (antialias, limits): (bool, wgpu::Limits),
        report: fn(&str),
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
                // The compressed formats the adapter has: a texture is made in one of them;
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
        device.on_uncaptured_error(std::sync::Arc::new(move |error| report(&format!("isard: {error}"))));

        let (target, format, alpha_mode) = match surface {
            Some(surface) => {
                let capabilities = surface.get_capabilities(&adapter);
                // Colors written as they are (no sRGB view): the shaders give them encoded already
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
    /// drawn into a texture of its own. Called between two frames, the commands of the last one sent: the former targets
    /// are destroyed at once, as a browser keeps the memory of those only dropped (`memory`)
    pub fn resize_frame(&mut self, size: (u32, u32)) {
        if size != self.size && size.0 > 0 && size.1 > 0 {
            for former in self.msaa.iter().chain([&self.depth]) {
                former.texture().destroy();
            }
            self.size = size;
            self.depth = depth_target(&self.device, size, self.samples);
            self.msaa = msaa_target(&self.device, (self.config.format, size), self.samples);
        }
    }

    /// The last frame drawn into the texture of a headless target: RGBA8, rows from the top; waits for the GPU. None on
    /// a canvas or a window
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn read_target(&self) -> Option<Vec<u8>> {
        let Target::Texture(texture) = &self.target else {
            return None;
        };
        let size = texture.size();
        // Rows of a copy into a buffer are aligned to 256 bytes
        let row = size.width * 4;
        let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read frame"),
            size: u64::from(padded * size.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(size.height),
                },
            },
            size,
        );
        self.queue.submit([encoder.finish()]);

        let mapped = super::memory::Mapped::default();

        super::memory::map_to_read(&buffer, &mapped);
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        if mapped.get() != Some(true) {
            return None;
        }

        Some(
            buffer
                .slice(..)
                .get_mapped_range()
                .ok()?
                .chunks_exact(padded as usize)
                .flat_map(|r| &r[..row as usize])
                .copied()
                .collect(),
        )
    }

    /// A texture of the frame's size and format, drawn into then read
    pub(super) fn frame_image(&self) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("frame image"),
            size: wgpu::Extent3d {
                width: self.size.0,
                height: self.size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
    }

    /// The frame's size (device pixels)
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The target's texture to draw a frame into; None when the surface has none to give now (a window hidden, its
    /// images all in use): the frame is left out, a later one may be drawn. A surface that changed under its
    /// configuration (a window moved to another screen) is configured again and asked once more
    ///
    /// # Errors
    ///
    /// When the surface is lost: no frame is drawn into it any more, its owner makes another
    pub fn frame_texture(&self) -> Result<Option<FrameTexture>, String> {
        use wgpu::CurrentSurfaceTexture as Current;

        let surface = match &self.target {
            Target::Surface(surface) => surface,
            Target::Texture(texture) => {
                return Ok(Some(FrameTexture {
                    view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
                    surface: None,
                }));
            }
        };
        let current = match surface.get_current_texture() {
            Current::Outdated => {
                surface.configure(&self.device, &self.config);
                surface.get_current_texture()
            }
            current => current,
        };

        match current {
            Current::Success(texture) | Current::Suboptimal(texture) => Ok(Some(FrameTexture {
                view: texture.texture.create_view(&wgpu::TextureViewDescriptor::default()),
                surface: Some(texture),
            })),
            Current::Timeout | Current::Occluded | Current::Outdated => Ok(None),
            Current::Lost => Err("the surface drawn into is lost".to_owned()),
            Current::Validation => Err("the surface drawn into gives no image".to_owned()),
        }
    }
}

/// Natively: a device for a window or without one, on the first adapter of Vulkan, Metal or DirectX 12, and the GPU
/// waited for
#[cfg(not(target_arch = "wasm32"))]
impl Device {
    /// The device drawing into `window`, `size` device pixels; `antialias`: the 3D multisampled; `report`: as `new`'s
    ///
    /// # Errors
    ///
    /// No adapter for the window, or the device or its surface refused
    pub async fn windowed<W>(
        window: std::sync::Arc<W>,
        size: (u32, u32),
        antialias: bool,
        report: fn(&str),
    ) -> Result<Self, String>
    where
        W: wgpu::WindowHandle + wgpu::rwh::HasDisplayHandle + std::fmt::Debug + 'static,
    {
        let instance = native_instance(wgpu::InstanceDescriptor::new_with_display_handle(Box::new(
            window.clone(),
        )));
        let surface = instance.create_surface(window).map_err(|e| e.to_string())?;
        let limits = wgpu::Limits::downlevel_defaults();

        Self::new(&instance, Some(surface), size, (antialias, limits), report).await
    }

    /// The device drawing into a texture of its own, `size` pixels, read back by `read_target`; `antialias`: the 3D
    /// multisampled; `report`: as `new`'s
    ///
    /// # Errors
    ///
    /// No adapter (no GPU nor software renderer), or the device refused
    pub async fn headless(size: (u32, u32), antialias: bool, report: fn(&str)) -> Result<Self, String> {
        let instance = native_instance(wgpu::InstanceDescriptor::new_without_display_handle());

        Self::new(
            &instance,
            None,
            size,
            (antialias, wgpu::Limits::downlevel_defaults()),
            report,
        )
        .await
    }

    /// Answers what the device has done since the last call (buffers mapped for reading: the GPU's timings, the
    /// picking, the depth's copies), without waiting: a browser does it between its tasks, an application once a frame
    ///
    /// # Errors
    ///
    /// When wgpu cannot wait for the GPU's work (a lost device is fatal, not an error here)
    pub fn poll(&self) -> Result<(), String> {
        self.device
            .poll(wgpu::PollType::Poll)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Waits until the GPU is done with the frames sent
    ///
    /// # Errors
    ///
    /// When wgpu cannot wait for the GPU's work (a lost device is fatal, not an error here)
    pub fn finish(&self) -> Result<(), String> {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// An instance of the native graphics APIs: Vulkan, Metal and DirectX 12
#[cfg(not(target_arch = "wasm32"))]
fn native_instance(mut descriptor: wgpu::InstanceDescriptor) -> wgpu::Instance {
    descriptor.backends = wgpu::Backends::PRIMARY;

    wgpu::Instance::new(descriptor)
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
