//! The masks of the raster layers (`isard_core::raster::mask`) applied in their pools: a tile the mask leaves out is cleared in
//! its slot, a tile it cuts has its texels left out cleared (their alpha 0, their colors kept for the filtering at the
//! cut) once its image is copied in. For each polygon crossing it, its rings' triangles invert the stencil's low bit of
//! the slot (even-odd: its holes), then its box marks the high bit where the low one is set, and clears the low one:
//! the polygons joined in the high bit. A triangle over the slot then clears where the high bit leaves out. Done once
//! a tile, never in a frame's passes: the ground, the stand-ins and the 3D layers a raster is draped on read the pool
//! as it is.

use crate::gpu::DEPTH;
use wgpu::util::DeviceExt as _;

/// What a slot of a pool is made, once its image is copied in
pub enum Job {
    /// Cleared, without an image: wholly left out
    Clear(u16),
    /// Its texels cleared outside the polygons (inside with `outside`): their vertices and counts, as `Cover::Cut`
    /// gives them
    Cut {
        slot: u16,
        vertices: Vec<[f32; 2]>,
        counts: Vec<u32>,
        outside: bool,
    },
}

/// The stencil's bit a polygon's rings count in, and the bit of the polygons joined
const COUNT: u32 = 0x01;
const KEPT: u32 = 0x80;

/// The pipelines of the masks and their stencil
pub struct MaskPass {
    /// A polygon's rings inverting the stencil's low bit
    count: wgpu::RenderPipeline,
    /// A polygon's box marking the high bit where the low one is set, clearing it
    mark: wgpu::RenderPipeline,
    /// The triangle over the slot clearing where the high bit equals the reference
    clear: wgpu::RenderPipeline,
    /// A stencil of a slot's side, made at the size of the first pool masked (another size: made again)
    stencil: Option<(u32, wgpu::TextureView)>,
}

const SHADER: &str = "
@vertex fn ring(@location(0) p: vec2<f32>) -> @builtin(position) vec4<f32> {
  return vec4<f32>(p, 0.0, 1.0);
}
@vertex fn cover(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn transparent() -> @location(0) vec4<f32> { return vec4<f32>(0.0); }";

impl MaskPass {
    pub fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("raster mask"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let invert = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::Always,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Invert,
        };
        // Where the low bit differs from the reference's (0): the high bit set, the low one cleared (the reference
        // written through `COUNT | KEPT`)
        let mark = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::NotEqual,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Replace,
        };
        let equal = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::Equal,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Keep,
        };
        let pipeline = |label, vertex, buffers: &[Option<wgpu::VertexBufferLayout>], face, (read, write), writes| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("transparent"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: writes,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState {
                        front: face,
                        back: face,
                        read_mask: read,
                        write_mask: write,
                    },
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let ring = wgpu::VertexBufferLayout {
            array_stride: 8,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2],
        };

        let none = wgpu::ColorWrites::empty();

        Self {
            count: pipeline(
                "raster mask: rings",
                "ring",
                &[Some(ring.clone())],
                invert,
                (COUNT, COUNT),
                none,
            ),
            mark: pipeline(
                "raster mask: box",
                "ring",
                &[Some(ring)],
                mark,
                (COUNT, COUNT | KEPT),
                none,
            ),
            // The alpha alone: the colors stay for the texels kept that the filtering mixes with them
            clear: pipeline(
                "raster mask: clear",
                "cover",
                &[],
                equal,
                (KEPT, 0),
                wgpu::ColorWrites::ALPHA,
            ),
            stencil: None,
        }
    }

    /// The stencil of a slot of side `size`
    fn stencil(&mut self, device: &wgpu::Device, size: u32) -> wgpu::TextureView {
        if let Some((side, view)) = &self.stencil
            && *side == size
        {
            return view.clone();
        }

        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("raster mask: stencil"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        self.stencil = Some((size, view.clone()));
        view
    }

    /// Applies the jobs of a pool of side `size`, after the copies of the frame (a command buffer of their own,
    /// submitted at once: before the frame's)
    pub fn apply(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        pool: &wgpu::Texture,
        size: u32,
        jobs: &[Job],
    ) {
        if jobs.is_empty() {
            return;
        }

        let stencil = self.stencil(device, size);
        let vertices: Vec<[f32; 2]> = jobs
            .iter()
            .flat_map(|job| match job {
                Job::Cut { vertices, .. } => vertices.as_slice(),
                Job::Clear(_) => &[],
            })
            .copied()
            .collect();
        // Made for the few tiles a frame uploads (a write into a kept buffer would pass through the GPU process's
        // transfer buffer as well)
        let buffer = (!vertices.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("raster mask: rings"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("raster mask"),
        });
        let mut first = 0u32;

        for job in jobs {
            let (Job::Clear(slot) | Job::Cut { slot, .. }) = job;
            let target = pool.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: u32::from(*slot),
                array_layer_count: Some(1),
                ..Default::default()
            });
            let clear = matches!(job, Job::Clear(_));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("raster mask"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if clear {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &stencil,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if let (Job::Cut { counts, outside, .. }, Some(buffer)) = (job, &buffer) {
                pass.set_vertex_buffer(0, buffer.slice(..));
                // Each polygon counted, then joined into the high bit over its box
                for &count in counts {
                    pass.set_pipeline(&self.count);
                    pass.draw(first..first + count, 0..1);
                    first += count;
                    pass.set_pipeline(&self.mark);
                    pass.set_stencil_reference(KEPT);
                    pass.draw(first..first + 6, 0..1);
                    first += 6;
                }
                // Within the polygons: cleared where none kept it; outside them: where one did
                pass.set_pipeline(&self.clear);
                pass.set_stencil_reference(if *outside { KEPT } else { 0 });
                pass.draw(0..3, 0..1);
            }
        }

        queue.submit([encoder.finish()]);
    }
}
