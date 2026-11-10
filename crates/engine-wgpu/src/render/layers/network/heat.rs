//! A network's halo as a heat map: its reached lines summed thin into a half-float target of `HEAT_SCALE` of the
//! canvas (`network.wgsl`'s `fragment_heat`), blurred by a separable gaussian as wide as the halo, laid under the lines
//! (the mean color, its opacity `1 - exp(-k·weight)` as blended layers grow). It costs the screen's pixels rather than
//! the streets drawn over each other: on a region, the halo's pass from 10–13 ms to 4–5.5 ms (#146's prototype).
//! Its blur and opacity fitted to the halo drawn directly (`fragment_halo`) over four views

use crate::layer::PassTimes;
use crate::render::Shared;

/// The heat map's format: weights summed over many lines
pub const HEAT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The heat map's resolution, a share of the canvas's
pub const HEAT_SCALE: f64 = 0.25;
/// Its lines' width (texels of the heat map)
const HEAT_LINE: f64 = 1.5;
/// The blur's sigma, a share of the halo's half width, and the opacity's scale: the least color difference with the
/// halo drawn directly
const SIGMA: f64 = 0.35;
const OPACITY_SCALE: f64 = 0.85;
/// Bytes between the uniforms of the passes (WebGPU's offset alignment)
const SLOT: u64 = 256;

/// The uniforms of a blur pass or of the laying (`heat.wgsl`'s `Blur`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BlurUniforms {
    step: [i32; 2],
    radius: i32,
    sigma: f32,
    k: f32,
    pad: [f32; 3],
}

/// The width (device pixels of the canvas) of the heat map's lines: `HEAT_LINE` texels, their half width (one more
/// for the antialiasing) in its texels as `fragment_heat` reads it
pub fn line_width() -> f64 {
    let half = (HEAT_LINE / 2.0 + 1.0) / HEAT_SCALE;

    2.0 * (half - 1.0)
}

/// The pipelines of the blur and of the laying, and the layout of their group (0: the source, the pass's uniforms,
/// a sampler)
pub struct Pipelines {
    layout: wgpu::BindGroupLayout,
    blur: wgpu::RenderPipeline,
    lay: wgpu::RenderPipeline,
}

impl Pipelines {
    pub fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("heat"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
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
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("heat"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{}\n{}", crate::render::shared::view::COMMON, include_str!("heat.wgsl")).into(),
            ),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("heat"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |fragment: &str, (format, samples), blend, depth_stencil| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil,
                multisample: crate::render::multisample(samples),
                multiview_mask: None,
                cache: None,
            })
        };

        Self {
            blur: pipeline("fragment_blur", (HEAT_FORMAT, 1), wgpu::BlendState::REPLACE, None),
            // Over the frame, premultiplied, in its pass (its depth neither tested nor written)
            lay: pipeline(
                "fragment_lay",
                shared.target(),
                wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
                Some(crate::render::no_depth()),
            ),
            layout,
        }
    }
}

/// The heat map's two targets (the lines summed into the first, blurred across into the second, back down into the
/// first) and their groups: the blur across, down, the laying
struct Targets {
    views: [wgpu::TextureView; 2],
    groups: [wgpu::BindGroup; 3],
    size: (u32, u32),
}

/// A layer's heat map: its targets (made with the canvas's size) and the uniforms of its three passes
pub struct Heat {
    uniforms: wgpu::Buffer,
    targets: Option<Targets>,
}

impl Heat {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("heat"),
                size: 3 * SLOT,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            targets: None,
        }
    }

    /// Its targets for a canvas of `canvas` device pixels (made again when that changed), the blur as wide as a halo
    /// reaching `reach` device pixels from its line, its opacity `opacity`
    pub fn prepare(
        &mut self,
        (device, queue, shared): (&wgpu::Device, &wgpu::Queue, &Shared),
        pipelines: &Pipelines,
        canvas: (u32, u32),
        (reach, opacity): (f64, f64),
    ) {
        let size = (
            ((f64::from(canvas.0) * HEAT_SCALE).ceil() as u32).max(1),
            ((f64::from(canvas.1) * HEAT_SCALE).ceil() as u32).max(1),
        );

        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            self.targets = Some(self.targets(device, shared, pipelines, size));
        }

        // A gaussian holding as much as the halo's quadratic falloff, its opacity such that a lone line's middle is
        // the halo's
        let sigma = (SIGMA * reach * HEAT_SCALE).max(0.5);
        let radius = (3.0 * sigma).ceil() as i32;
        let k = OPACITY_SCALE * opacity * (2.0 * std::f64::consts::PI).sqrt() * sigma / HEAT_LINE;
        let pass = |step: [i32; 2]| BlurUniforms {
            step,
            radius,
            sigma: sigma as f32,
            k: k as f32,
            pad: [0.0; 3],
        };

        // The blur across, down, then the laying
        for (slot, step) in [[1, 0], [0, 1], [0, 0]].into_iter().enumerate() {
            queue.write_buffer(&self.uniforms, slot as u64 * SLOT, bytemuck::bytes_of(&pass(step)));
        }
    }

    fn targets(&self, device: &wgpu::Device, shared: &Shared, pipelines: &Pipelines, size: (u32, u32)) -> Targets {
        let view = || {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("heat"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: HEAT_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let views = [view(), view()];
        let group = |source: &wgpu::TextureView, slot: u64| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("heat"),
                layout: &pipelines.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(source),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.uniforms,
                            offset: slot * SLOT,
                            size: wgpu::BufferSize::new(size_of::<BlurUniforms>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&shared.linear),
                    },
                ],
            })
        };
        let groups = [group(&views[0], 0), group(&views[1], 1), group(&views[0], 2)];

        Targets { views, groups, size }
    }

    /// The pass the heat map's lines are summed into (its first target, cleared); None before `prepare`
    pub fn lines_pass<'a>(
        &self,
        encoder: &'a mut wgpu::CommandEncoder,
        times: &mut PassTimes<'_, '_>,
    ) -> Option<wgpu::RenderPass<'a>> {
        let targets = self.targets.as_ref()?;

        Some(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("heat"),
            color_attachments: &[Some(cleared(&targets.views[0]))],
            timestamp_writes: times.render(),
            ..Default::default()
        }))
    }

    /// Blurs the lines summed: across into the second target, down back into the first
    pub fn blur(&self, encoder: &mut wgpu::CommandEncoder, pipelines: &Pipelines, times: &mut PassTimes<'_, '_>) {
        let Some(targets) = &self.targets else {
            return;
        };

        for (into, group) in [
            (&targets.views[1], &targets.groups[0]),
            (&targets.views[0], &targets.groups[1]),
        ] {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("blur"),
                color_attachments: &[Some(cleared(into))],
                timestamp_writes: times.render(),
                ..Default::default()
            });

            pass.set_pipeline(&pipelines.blur);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Lays the heat map over the frame
    pub fn lay(&self, pass: &mut wgpu::RenderPass<'_>, pipelines: &Pipelines) {
        let Some(targets) = &self.targets else {
            return;
        };

        pass.set_pipeline(&pipelines.lay);
        pass.set_bind_group(0, &targets.groups[2], &[]);
        pass.draw(0..3, 0..1);
    }
}

/// A target cleared to transparent, kept
fn cleared(view: &wgpu::TextureView) -> wgpu::RenderPassColorAttachment<'_> {
    wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            store: wgpu::StoreOp::Store,
        },
    }
}
