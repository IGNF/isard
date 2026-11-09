//! The polar caps of a raster layer: past Web Mercator's last latitude (85.05°), where no tile reaches, each pole's
//! image drawn by the page from the layer's grid (longitudes and latitudes, a polar grid) as an azimuthal view of the
//! pole, laid on a disc of the globe (`backdrop::globe`, `caps.wgsl`). Asked for once the globe shows, kept in a
//! texture of two layers (the north, the south).

use super::fetch;
use std::cell::RefCell;
use std::rc::Rc;

/// Pixels across a cap's image: some 1.1 km a pixel, finer than the globe shows it before it turns into the plane
pub const CAP_PX: u32 = 1024;

/// A pole's image arrived, not uploaded yet
type Inbox = Rc<RefCell<Vec<(u32, web_sys::ImageBitmap)>>>;

/// The style of a layer's caps, as `caps.wgsl` reads it: opacity, saturation
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CapUniforms {
    style: [f32; 4],
}

/// The layout of a layer's caps' group (1 in `caps.wgsl`): its style, its images, their sampler
pub fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("caps"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// A raster layer's polar caps: their loader, their images, what arrived
pub struct Caps {
    /// `(pole, size, signal) => Promise<ImageBitmap | null>`
    loader: js_sys::Function,
    texture: wgpu::Texture,
    uniforms: wgpu::Buffer,
    /// Its style and images, as `caps.wgsl` binds them (group 1)
    pub group: wgpu::BindGroup,
    /// Both asked for (once the globe shows), and which are in the texture
    asked: bool,
    pub ready: [bool; 2],
    controller: Option<web_sys::AbortController>,
    inbox: Inbox,
    /// Copied this frame: closed once it is submitted (`release`)
    uploaded: Vec<web_sys::ImageBitmap>,
}

impl Caps {
    /// The caps drawn by `loader`, none asked for yet
    pub fn new(device: &wgpu::Device, loader: js_sys::Function) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("caps"),
            size: wgpu::Extent3d {
                width: CAP_PX,
                height: CAP_PX,
                depth_or_array_layers: 2,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("caps"),
            size: size_of::<CapUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("caps"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("caps"),
            layout: &layout(device),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        Self {
            loader,
            texture,
            uniforms,
            group,
            asked: false,
            ready: [false; 2],
            controller: None,
            inbox: Rc::default(),
            uploaded: Vec::new(),
        }
    }

    /// Another loader (the layer's source changed): its caps asked for again, the old ones shown until they arrive
    pub fn set_loader(&mut self, loader: js_sys::Function) {
        if let Some(controller) = self.controller.take() {
            controller.abort();
        }
        self.inbox.borrow_mut().drain(..).for_each(|(_, bitmap)| bitmap.close());
        self.loader = loader;
        self.asked = false;
    }

    /// Asks for both caps once the globe shows (`globe`: its factor), uploads those arrived, writes the layer's style;
    /// `redraw` asked for as each arrives
    pub fn prepare(&mut self, queue: &wgpu::Queue, globe: f64, style: [f32; 2], redraw: &Rc<dyn Fn()>) {
        if globe > 0.0 && !self.asked {
            self.request(redraw);
        }

        for (pole, bitmap) in self.inbox.borrow_mut().drain(..) {
            queue.copy_external_image_to_texture(
                &wgpu::CopyExternalImageSourceInfo {
                    source: wgpu::ExternalImageSource::ImageBitmap(bitmap.clone()),
                    origin: wgpu::Origin2d::ZERO,
                    flip_y: false,
                },
                wgpu::CopyExternalImageDestInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: pole },
                    aspect: wgpu::TextureAspect::All,
                    color_space: wgpu::PredefinedColorSpace::Srgb,
                    premultiplied_alpha: false,
                },
                wgpu::Extent3d {
                    width: CAP_PX,
                    height: CAP_PX,
                    depth_or_array_layers: 1,
                },
            );
            self.ready[pole as usize] = true;
            self.uploaded.push(bitmap);
        }

        let [opacity, saturation] = style;

        queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&CapUniforms {
                style: [opacity, saturation, 0.0, 0.0],
            }),
        );
    }

    /// Closes the images copied this frame, once it is submitted
    pub fn release(&mut self) {
        self.uploaded.drain(..).for_each(|bitmap| bitmap.close());
    }

    /// Asks the loader for both caps; one it has nothing for, or fails, stays the globe's color
    fn request(&mut self, redraw: &Rc<dyn Fn()>) {
        let Ok(controller) = web_sys::AbortController::new() else {
            return;
        };

        self.asked = true;
        for pole in 0..2 {
            let (loader, signal, inbox, redraw) = (
                self.loader.clone(),
                controller.signal(),
                self.inbox.clone(),
                redraw.clone(),
            );

            wasm_bindgen_futures::spawn_local(async move {
                if let Ok(bitmap) = fetch::draw_cap(&loader, pole, CAP_PX as i32, &signal).await {
                    if signal.aborted() {
                        bitmap.close();
                    } else {
                        inbox.borrow_mut().push((pole, bitmap));
                        redraw();
                    }
                }
            });
        }
        self.controller = Some(controller);
    }
}

impl Drop for Caps {
    fn drop(&mut self) {
        if let Some(controller) = self.controller.take() {
            controller.abort();
        }
        self.inbox.borrow_mut().drain(..).for_each(|(_, bitmap)| bitmap.close());
        self.release();
        self.texture.destroy();
    }
}
