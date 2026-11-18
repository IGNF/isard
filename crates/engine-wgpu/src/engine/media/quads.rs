//! Quads (`addQuad`): an image (a video's frames, a photo) laid on four corners in space, drawn in the frame's pass once
//! the layers are drawn, behind what stands before it (the frame's depth, not written). Its corners are put in the local
//! frame at each frame, metres above the ground under their middle; its texture coordinates are projective
//! (`isard_core::media::projector::projective`, `quads.wgsl`). The image is copied as a projector's (`images::copy_image`)

use crate::engine::Engine;
use crate::engine::analysis::viewshed::{texture_entry, uniform_entry};
#[cfg(target_arch = "wasm32")]
use crate::engine::media::images::copy_image;
use glam::{DVec2, DVec3};
use isard_core::view::camera::View;
use wasm_bindgen::prelude::*;

/// A quad's uniforms (`quads.wgsl`'s `Quad`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct QuadUniforms {
    corners: [[f32; 4]; 4],
    style: [f32; 4],
}

/// A quad set by the page and its GPU side: its image, its uniforms and its group (made with the image)
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(dead_code, reason = "its image is the page's (`setQuadImage`), in WebAssembly only")
)]
struct Slot {
    id: u32,
    corners: [DVec3; 4],
    opacity: f32,
    image: Option<(wgpu::Texture, wgpu::TextureView)>,
    uniforms: wgpu::Buffer,
    group: Option<wgpu::BindGroup>,
}

/// The quads, their pipeline and its group's layout
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        dead_code,
        reason = "their images are the page's (`setQuadImage`), in WebAssembly only"
    )
)]
pub(in crate::engine) struct Quads {
    slots: Vec<Slot>,
    next: u32,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

/// The page's corners: from the image's top left, clockwise, three numbers each (longitude, latitude, metres above
/// the ground; 0 where not finite)
fn corners(numbers: &[f64]) -> [DVec3; 4] {
    let at = |i: usize| numbers.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0);

    std::array::from_fn(|k| DVec3::new(at(k * 3), at(k * 3 + 1).clamp(-85.0, 85.0), at(k * 3 + 2)))
}

impl Quads {
    /// The quad `id`, if there is one
    fn slot_mut(&mut self, id: u32) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.id == id)
    }

    fn new(engine: &Engine) -> Self {
        let device = &engine.gpu.device;
        let shared = &engine.shared;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quad"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, false),
                texture_entry(
                    1,
                    wgpu::TextureSampleType::Float { filterable: true },
                    wgpu::TextureViewDimension::D2,
                ),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quad"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{}\n{}", crate::render::shared::view::WGSL, include_str!("quads.wgsl")).into(),
            ),
        });
        let pipeline = crate::render::pipeline(
            device,
            &shared.pipeline_layout(device, "quad", &[&layout]),
            &module,
            shared.target(),
            crate::render::PipelineParts {
                label: "quad",
                vertex: "vertex_quad",
                buffers: &[],
                fragment: "fragment_quad",
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                depth_stencil: crate::render::occluded(wgpu::StencilState::default()),
                write_mask: wgpu::ColorWrites::ALL,
                pick: false,
            },
        );

        Self {
            slots: Vec::new(),
            next: 0,
            pipeline,
            layout,
        }
    }
}

impl Engine {
    /// Whether a quad has an image to show
    pub(in crate::engine) fn wants_quads(&self) -> bool {
        self.quads
            .as_ref()
            .is_some_and(|q| q.slots.iter().any(|s| s.group.is_some()))
    }

    /// The quads' corners in the local frame of `view`
    pub(in crate::engine) fn prepare_quads(&self, view: &View) {
        let Some(quads) = &self.quads else {
            return;
        };

        for slot in quads.slots.iter().filter(|s| s.group.is_some()) {
            let middle = slot.corners.iter().fold(DVec2::ZERO, |sum, c| sum + c.truncate()) / 4.0;
            let ground = self
                .relief_at(isard_core::view::camera::mercator(middle.x, middle.y))
                .unwrap_or(0.0);
            let local = slot.corners.map(|c| view.geodetic(DVec3::new(c.x, c.y, ground + c.z)));
            let q = isard_core::media::projector::projective(local);

            self.gpu.queue.write_buffer(
                &slot.uniforms,
                0,
                bytemuck::bytes_of(&QuadUniforms {
                    corners: std::array::from_fn(|i| {
                        let p = local[i];

                        [p.x as f32, p.y as f32, p.z as f32, q[i] as f32]
                    }),
                    style: [slot.opacity, 0.0, 0.0, 0.0],
                }),
            );
        }
    }

    /// Draws the quads with an image in the frame's pass
    pub(in crate::engine) fn draw_quads(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(quads) = &self.quads else {
            return;
        };

        pass.set_pipeline(&quads.pipeline);
        pass.set_bind_group(0, &self.view_binding.group, &[]);
        for group in quads.slots.iter().filter_map(|s| s.group.as_ref()) {
            pass.set_bind_group(1, group, &[]);
            pass.draw(0..4, 0..1);
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// A quad showing an image (`setQuadImage`) on `corners` (twelve numbers: longitude, latitude in degrees and metres
    /// above the ground under its middle of each corner, from the image's top left, clockwise) at `opacity`;
    /// its id
    #[wasm_bindgen(js_name = addQuad)]
    pub fn add_quad(&mut self, corners: &[f64], opacity: f32) -> u32 {
        let mut quads = self.quads.take().unwrap_or_else(|| Quads::new(self));
        let id = quads.next;

        quads.next += 1;
        quads.slots.push(Slot {
            id,
            corners: self::corners(corners),
            opacity: opacity.clamp(0.0, 1.0),
            image: None,
            uniforms: self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("quad"),
                size: size_of::<QuadUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            group: None,
        });
        self.quads = Some(quads);

        id
    }

    /// Moves a quad's corners, or changes its opacity (as `addQuad`)
    #[wasm_bindgen(js_name = setQuad)]
    pub fn set_quad(&mut self, id: u32, corners: &[f64], opacity: f32) {
        if let Some(slot) = self.quads.as_mut().and_then(|q| q.slot_mut(id)) {
            slot.corners = self::corners(corners);
            slot.opacity = opacity.clamp(0.0, 1.0);
            (self.redraw)();
        }
    }

    /// Removes a quad
    #[wasm_bindgen(js_name = removeQuad)]
    pub fn remove_quad(&mut self, id: u32) {
        if let Some(quads) = &mut self.quads {
            quads.slots.retain(|s| s.id != id);
            (self.redraw)();
        }
    }
}

/// The web adapter's export: a video's frames, or an image, of the page
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// The image a quad shows, copied now (as `setProjectorImage`)
    #[wasm_bindgen(js_name = setQuadImage)]
    pub fn set_quad_image(
        &mut self,
        id: u32,
        #[wasm_bindgen(unchecked_param_type = "HTMLVideoElement | HTMLCanvasElement | ImageBitmap")] image: &JsValue,
    ) {
        let Some(quads) = &mut self.quads else {
            return;
        };
        // The slot borrowed apart from the layout its group is made with
        let Some(slot) = quads.slots.iter_mut().find(|s| s.id == id) else {
            return;
        };

        let Some(made) = copy_image((&self.gpu, &self.shared.mips), &mut slot.image, image) else {
            return;
        };

        // A new texture: its group made again
        if made {
            slot.group = None;
        }
        if slot.group.is_none()
            && let Some((_, view)) = &slot.image
        {
            slot.group = Some(self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("quad"),
                layout: &quads.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: slot.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.shared.images),
                    },
                ],
            }));
        }
        (self.redraw)();
    }
}
