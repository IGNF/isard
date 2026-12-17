//! The polar caps of a raster layer: past Web Mercator's last latitude (85.05°), where no tile reaches, each pole's
//! image an azimuthal view of the pole drawn from the layer's grid (longitudes and latitudes, a polar grid), laid on a
//! disc of the globe (`backdrop::globe`, `caps.wgsl`). The page plans each pole and gives the mosaic of its source
//! images; the GPU draws the pole from it as it draws a reprojected tile (`isard_scene::raster::mask::Job::Reproject`).
//! Asked for once the globe shows, kept in a target of two layers (the north, the south).

use crate::host::{Abort, Aborts, CapLoader, DecodedImage, DrawsCaps, Image, Mosaic};
use isard_rhi::memory::{Gpu, TargetFormat};
use isard_rhi::wgpu::memory::Memory;
use isard_scene::raster::mask::{Job, MaskJobs, Masking};
use std::cell::RefCell;
use std::rc::Rc;

/// Pixels across a cap's image: some 1.1 km a pixel, finer than the globe shows it before it turns into the plane
pub const CAP_PX: u32 = 1024;

/// A pole's mosaic arrived, not drawn yet
type Inbox = Rc<RefCell<Vec<(u32, Mosaic<Image>)>>>;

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
    /// The application's (`host::DrawsCaps`): the page's `(pole, size, signal) => Promise<Mosaic | null>`
    loader: CapLoader,
    /// Both poles' images, its layers the north and the south, drawn by the GPU
    image: isard_rhi::memory::Image,
    /// The poles drawn this frame from their mosaics, before the globe reads them
    jobs: MaskJobs,
    uniforms: wgpu::Buffer,
    /// Its style and images, as `caps.wgsl` binds them (group 1)
    pub group: wgpu::BindGroup,
    /// Both asked for (once the globe shows), and which are in the texture
    asked: bool,
    pub ready: [bool; 2],
    abort: Option<Abort>,
    inbox: Inbox,
    /// Copied this frame: closed once it is submitted (`release`)
    uploaded: Vec<Image>,
}

impl Caps {
    /// The caps given by `loader`, none asked for yet
    ///
    /// # Errors
    ///
    /// When the GPU makes no target of `CAP_PX` a side
    pub fn new(memory: &Memory, loader: CapLoader) -> Result<Self, String> {
        let device = memory.device();
        let image = memory.target_layers(TargetFormat::Colors, (CAP_PX, CAP_PX), 2)?;
        let view = memory
            .objects()
            .view(image.object())
            .cloned()
            .ok_or("the caps' target has no view")?;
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

        Ok(Self {
            loader,
            image,
            jobs: MaskJobs::default(),
            uniforms,
            group,
            asked: false,
            ready: [false; 2],
            abort: None,
            inbox: Rc::default(),
            uploaded: Vec::new(),
        })
    }

    /// Another loader (the layer's source changed): its caps asked for again, the old ones shown until they arrive
    pub fn set_loader(&mut self, loader: CapLoader) {
        if let Some(abort) = self.abort.take() {
            abort.abort();
        }
        self.inbox
            .borrow_mut()
            .drain(..)
            .for_each(|(_, mosaic)| DecodedImage::close(&mosaic.image));
        self.loader = loader;
        self.asked = false;
    }

    /// Asks for both caps once the globe shows (`globe`: its factor), queues the drawing of those arrived, writes the
    /// layer's style; `redraw` asked for as each arrives
    pub fn prepare(&mut self, memory: &Memory, globe: f64, style: [f32; 2], redraw: &Rc<dyn Fn()>) {
        if globe > 0.0 && !self.asked {
            self.request(redraw);
        }

        for (pole, mut mosaic) in self.inbox.borrow_mut().drain(..) {
            let picture = memory.picture(mosaic.image.size(), false).and_then(|picture| {
                memory.copy_image(mosaic.image.source(), &picture, 0)?;

                Ok(picture)
            });

            if let Ok(picture) = picture {
                self.jobs.push(Job::Reproject {
                    slot: pole as u16,
                    mosaic: picture,
                    mesh: std::mem::take(&mut mosaic.mesh),
                });
                self.ready[pole as usize] = true;
            }
            self.uploaded.push(mosaic.image);
        }
        self.jobs.prepare(memory, CAP_PX);

        let queue = memory.queue();

        let [opacity, saturation] = style;

        queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&CapUniforms {
                style: [opacity, saturation, 0.0, 0.0],
            }),
        );
    }

    /// The poles to draw this frame, as the frame draws a pool's slots (`isard_scene::raster::mask`)
    #[must_use]
    pub fn drawing(&self) -> Masking<'_> {
        Masking {
            jobs: &self.jobs,
            pool: &self.image,
        }
    }

    /// Closes the images copied this frame, once it is submitted
    pub fn release(&mut self) {
        self.uploaded.drain(..).for_each(|image| DecodedImage::close(&image));
    }

    /// Asks the loader for both caps; one it has nothing for, or fails, stays the globe's color
    fn request(&mut self, redraw: &Rc<dyn Fn()>) {
        let Some(abort) = Abort::start() else {
            return;
        };

        self.asked = true;
        for pole in 0..2 {
            let (loader, abort, inbox, redraw) =
                (self.loader.clone(), abort.clone(), self.inbox.clone(), redraw.clone());

            crate::host::spawn(async move {
                if let Ok(mosaic) = loader.cap(pole, CAP_PX, &abort).await {
                    if abort.aborted() {
                        DecodedImage::close(&mosaic.image);
                    } else {
                        inbox.borrow_mut().push((pole, mosaic));
                        redraw();
                    }
                }
            });
        }
        self.abort = Some(abort);
    }
}

impl Drop for Caps {
    fn drop(&mut self) {
        if let Some(abort) = self.abort.take() {
            abort.abort();
        }
        self.inbox
            .borrow_mut()
            .drain(..)
            .for_each(|(_, mosaic)| DecodedImage::close(&mosaic.image));
        self.release();
    }
}
