//! Projectors (`addProjector`): a camera's image (a video's frames, a photo) thrown onto the scene from where it stood.
//! The solid scene is drawn from each projector into a texture of depths (in colors, as a viewshed's face); a pass over
//! the screen, in the frame once the layers are drawn, puts each pixel back in the local frame from the camera's depth
//! of the solid scene (`scene::SceneDepth`), and where the projector sees it lays the image's color there
//! (`projectors/project.wgsl`). The image is copied when the page has a new one (`setProjectorImage`: a video's new
//! frame), at the size of the first. The projector's view: `geo::projector`
//!
//! The scene drawn from a projector is the one the frame selected, as for the viewshed: tiles out of the camera's view
//! are not there to hide anything.

use super::Engine;
use super::timing::{FrameParts, Part};
use super::viewshed::{screen_pipeline, texture_entry, uniform_entry};
use crate::layer::Encode;
use geo::projector::Projector;
use geo::view::camera::View;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

/// Pixels of a side of a projector's depth
const SIDE: u32 = 1024;

/// A projector's uniforms (`project.wgsl`'s `Project`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ProjectUniforms {
    inverse: [f32; 16],
    matrix: [f32; 16],
    eye: [f32; 4],
    range: [f32; 4],
    size: [f32; 4],
}

/// A projector set by the page and its GPU side: its depth of the scene, its image, its view's group, its uniforms and
/// its group (made again when the camera's depth or the image change); this frame, its view
struct Slot {
    id: u32,
    projector: Projector,
    opacity: f32,
    depth: wgpu::TextureView,
    image: Option<(wgpu::Texture, wgpu::TextureView)>,
    view: (wgpu::Buffer, wgpu::BindGroup),
    uniforms: wgpu::Buffer,
    group: Option<(wgpu::TextureView, wgpu::BindGroup)>,
    from: Option<View>,
}

/// The projectors, their pass and its layout, the sampler of their images, the depth buffer their depths are drawn with
/// in turn
pub(super) struct Projectors {
    slots: Vec<Slot>,
    next: u32,
    project: (wgpu::RenderPipeline, wgpu::BindGroupLayout),
    sampler: wgpu::Sampler,
    depth: wgpu::TextureView,
}

/// A texture of `SIDE` × `SIDE` pixels
fn side_texture(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: SIDE,
                height: SIDE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// Copies the page's image (a video's current frame or an image bitmap) into `image`, made at its size (the device's
/// largest at most), made again when the size changes (a stream's resolution, another photo) or the kind: None if
/// there was none to copy, else whether the texture was made (the groups binding it to make again). An image bitmap, a
/// still image (a photo), gets its mipmaps (`mips`), seen from far without shimmering; a video's frames, copied at each
/// one, do not
pub(super) fn copy_image(
    (gpu, mips): (&crate::gpu::Gpu, &std::cell::OnceCell<crate::render::mips::Mips>),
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

        mips.get_or_init(|| crate::render::mips::Mips::new(&gpu.device))
            .generate(&gpu.device, &mut encoder, texture);
        gpu.queue.submit([encoder.finish()]);
    }

    Some(made)
}

impl Projectors {
    fn new(engine: &Engine) -> Self {
        let device = &engine.gpu.device;
        let unfiltered = wgpu::TextureSampleType::Float { filterable: false };
        let d2 = wgpu::TextureViewDimension::D2;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("projector"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT, false),
                texture_entry(1, unfiltered, d2),
                texture_entry(2, unfiltered, d2),
                texture_entry(3, wgpu::TextureSampleType::Float { filterable: true }, d2),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("projector"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}",
                    include_str!("viewshed/screen.wgsl"),
                    include_str!("projectors/project.wgsl")
                )
                .into(),
            ),
        });
        let project = screen_pipeline(
            device,
            (&module, "fragment_project"),
            &layout,
            wgpu::ColorTargetState {
                format: engine.gpu.config.format,
                blend: Some(crate::render::BLEND),
                write_mask: wgpu::ColorWrites::ALL,
            },
            (
                Some(crate::render::no_depth()),
                crate::render::multisample(engine.gpu.samples),
            ),
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("projector"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        Self {
            slots: Vec::new(),
            next: 0,
            project: (project, layout),
            sampler,
            depth: side_texture(device, "projector depth buffer", crate::gpu::DEPTH),
        }
    }

    /// The projectors with an image, those drawn
    fn shown(&self) -> impl Iterator<Item = &Slot> {
        self.slots.iter().filter(|s| s.image.is_some() && s.from.is_some())
    }
}

impl Slot {
    /// Its group reading the camera's `depth`, made again when it or the image change
    fn bind(
        &mut self,
        (device, layout, sampler): (&wgpu::Device, &wgpu::BindGroupLayout, &wgpu::Sampler),
        depth: &wgpu::TextureView,
    ) {
        let Some((_, image)) = &self.image else {
            return;
        };

        if self.group.as_ref().is_some_and(|(bound, _)| bound == depth) {
            return;
        }

        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("projector"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.depth),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(image),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });

        self.group = Some((depth.clone(), group));
    }
}

impl Engine {
    /// Whether a projector has an image to throw: the camera's depth of the solid scene is then drawn
    pub(super) fn wants_projectors(&self) -> bool {
        self.projectors
            .as_ref()
            .is_some_and(|p| p.slots.iter().any(|s| s.image.is_some()))
    }

    /// The projectors' frame: their eyes and views seen from `view`, their groups and uniforms (`depth`: the camera's
    /// depth of the solid scene)
    pub(super) fn prepare_projectors(&mut self, view: &View, size: (u32, u32), depth: &wgpu::TextureView) {
        let Some(mut projectors) = self.projectors.take() else {
            return;
        };
        let flat = self.terrain.is_none() && view.globe.factor <= 0.0;
        let Projectors {
            slots,
            project: (_, layout),
            sampler,
            ..
        } = &mut projectors;

        for slot in slots.iter_mut().filter(|s| s.image.is_some()) {
            let observer = &slot.projector.observer;
            let ground = self.relief_at(geo::view::camera::mercator(observer.position.x, observer.position.y));
            let eye = slot.projector.eye(view, ground.unwrap_or(0.0));
            let from = slot.projector.view(view, &eye);
            let e = eye.eye;

            crate::render::view::write_as(
                &self.gpu.queue,
                &slot.view.0,
                &from,
                (0, true),
                &crate::render::view::NO_CLIP,
            );
            self.gpu.queue.write_buffer(
                &slot.uniforms,
                0,
                bytemuck::bytes_of(&ProjectUniforms {
                    inverse: crate::render::matrix(&view.inverse),
                    matrix: crate::render::clip_matrix(&from.view_proj),
                    eye: [e.x as f32, e.y as f32, e.z as f32, if flat { 1.0 } else { 0.0 }],
                    range: [eye.range as f32, eye.near as f32, eye.far as f32, eye.per_metre as f32],
                    size: [size.0 as f32, size.1 as f32, SIDE as f32, slot.opacity],
                }),
            );
            slot.bind((&self.gpu.device, layout, sampler), depth);
            slot.from = Some(from);
        }
        self.projectors = Some(projectors);
    }

    /// Records each projector's depth of the solid scene, before the frame's pass
    pub(super) fn encode_projectors(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        mut parts: Option<&mut FrameParts>,
    ) {
        let Some(projectors) = &self.projectors else {
            return;
        };

        for slot in projectors.shown() {
            let Some(view) = &slot.from else {
                continue;
            };
            let writes = parts.as_mut().and_then(|p| p.next(Part::Projectors));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("projector depth"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &slot.depth,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &projectors.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
                }),
                timestamp_writes: writes,
                ..Default::default()
            });
            let encode = Encode {
                view,
                view_group: &slot.view.1,
                // The scene as it stands (`NO_CLIP`)
                clipped: false,
                ..*encode
            };

            self.encode_solid_depth(&mut pass, &encode, false);
        }
    }

    /// Lays the projectors' images over the frame drawn so far
    pub(super) fn draw_projectors(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(projectors) = &self.projectors else {
            return;
        };

        pass.set_pipeline(&projectors.project.0);
        for slot in projectors.shown() {
            if let Some((_, group)) = &slot.group {
                pass.set_bind_group(0, group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
    }

    /// The projector `id`, if there is one
    fn projector_mut(&mut self, id: u32) -> Option<&mut Slot> {
        self.projectors.as_mut()?.slots.iter_mut().find(|s| s.id == id)
    }
}

#[wasm_bindgen]
impl Engine {
    /// A projector throwing an image onto the scene (`setProjectorImage`), from `projector` (`geo::projector::NUMBERS`
    /// numbers: longitude, latitude, metres above the ground, range in metres, heading, tilt, roll, angles of view
    /// across and up in degrees) at `opacity`; its id
    #[wasm_bindgen(js_name = addProjector)]
    pub fn add_projector(&mut self, projector: &[f64], opacity: f32) -> u32 {
        let mut projectors = self.projectors.take().unwrap_or_else(|| Projectors::new(self));
        let device = &self.gpu.device;
        let id = projectors.next;

        projectors.next += 1;
        projectors.slots.push(Slot {
            id,
            projector: Projector::new(projector),
            opacity: opacity.clamp(0.0, 1.0),
            depth: side_texture(device, "projector depth", crate::render::SCENE_DEPTH_FORMAT),
            image: None,
            view: self.view_binding.pick_group(device),
            uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("projector"),
                size: size_of::<ProjectUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            group: None,
            from: None,
        });
        self.projectors = Some(projectors);

        id
    }

    /// Moves a projector, or changes its angles or opacity (as `addProjector`)
    #[wasm_bindgen(js_name = setProjector)]
    pub fn set_projector(&mut self, id: u32, projector: &[f64], opacity: f32) {
        if let Some(slot) = self.projector_mut(id) {
            slot.projector = Projector::new(projector);
            slot.opacity = opacity.clamp(0.0, 1.0);
            (self.redraw)();
        }
    }

    /// The image a projector throws, copied now: a video (its current frame: called again at each new one) or an image
    /// bitmap, the size of the first kept
    #[wasm_bindgen(js_name = setProjectorImage)]
    pub fn set_projector_image(
        &mut self,
        id: u32,
        #[wasm_bindgen(unchecked_param_type = "HTMLVideoElement | ImageBitmap")] image: &JsValue,
    ) {
        let slot = self
            .projectors
            .as_mut()
            .and_then(|p| p.slots.iter_mut().find(|s| s.id == id));

        if let Some(slot) = slot
            && let Some(made) = copy_image((&self.gpu, &self.shared.mips), &mut slot.image, image)
        {
            // A new texture: the group binding it made again with the next frame's
            if made {
                slot.group = None;
            }
            (self.redraw)();
        }
    }

    /// Removes a projector
    #[wasm_bindgen(js_name = removeProjector)]
    pub fn remove_projector(&mut self, id: u32) {
        if let Some(projectors) = &mut self.projectors {
            projectors.slots.retain(|s| s.id != id);
            (self.redraw)();
        }
    }
}
