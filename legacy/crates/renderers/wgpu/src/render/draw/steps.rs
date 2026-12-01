//! A material's pipelines on wgpu, made from its description alone (`isard_rhi::pipeline`, through
//! `isard_rhi::wgpu::pipeline`): in each pass it
//! takes part in, a pipeline per step, in turn; its vertices, depth, stencil, colors and blending as the step says.
//! Each material's module is its own (`Material::shader`); the groups are the pipeline layout's of whose materials they
//! are (an extrusion layer's, the vector tiles')

use crate::render::shaders;
use crate::render::{Clippable, Shared};
use isard_graphic_engine::renderer::draw::{Material, Pass};
use isard_rhi::pipeline::Step;
use isard_rhi::wgpu::pipeline::{attributes, blend, buffer, compare, primitive, stencil};

/// The passes a material can take part in, in `Steps`' order
const PASSES: [Pass; 5] = [Pass::Color, Pass::Depth, Pass::Lights, Pass::Pick, Pass::Offscreen];

/// The pipelines of some materials binding the same groups, in each pass, in turn; plain and cut by the clipping
/// volume (those of a material whose module reads it: `clipped`)
pub struct Steps(Clippable<Vec<(Material, [Vec<wgpu::RenderPipeline>; 5])>>);

impl Steps {
    /// The steps of `materials`, their groups those of `pipeline_layout`; the clipped ones made when first drawn
    pub fn new(
        device: &wgpu::Device,
        shared: &Shared,
        pipeline_layout: wgpu::PipelineLayout,
        (label, materials): (&'static str, &'static [Material]),
    ) -> Self {
        let device = device.clone();
        let targets = [false, true].map(|pick| (shared.color_target(pick), shared.multisample(pick)));
        let format = shared.format;

        Self(Clippable::new(move |clipped| {
            // A module per shader, by its label: the materials sharing one compile it once
            let mut modules: Vec<(&'static str, wgpu::ShaderModule)> = Vec::new();

            materials
                .iter()
                .map(|&material| {
                    let shader = material.shader();
                    let name = shader.label();

                    if !modules.iter().any(|(n, _)| *n == name) {
                        modules.push((name, shaders::module(&device, &shader)));
                    }

                    let module = &modules
                        .iter()
                        .find(|(n, _)| *n == name)
                        .unwrap_or_else(|| unreachable!("pushed above"))
                        .1;
                    let made = Made {
                        device: &device,
                        module,
                        layout: &pipeline_layout,
                        label,
                        targets: &targets,
                        format,
                        clipped,
                    };

                    (material, PASSES.map(|pass| made.steps(material, pass)))
                })
                .collect()
        }))
    }

    /// The pipelines drawing `material` in `pass`, in turn; `clipped`, cut by the clipping volume. None for a material
    /// not among its own, or not drawn in `pass`
    pub fn get(&self, material: Material, pass: Pass, clipped: bool) -> &[wgpu::RenderPipeline] {
        let at = PASSES.iter().position(|&p| p == pass).unwrap_or_else(|| unreachable!());

        self.0
            .get(clipped && material.clipped())
            .iter()
            .find(|(m, _)| *m == material)
            .map_or(&[], |(_, passes)| &passes[at])
    }
}

/// What a material's pipelines are made with
struct Made<'a> {
    device: &'a wgpu::Device,
    module: &'a wgpu::ShaderModule,
    layout: &'a wgpu::PipelineLayout,
    label: &'static str,
    /// The frame's and the picking pass's (color, multisampling)
    targets: &'a [(wgpu::ColorTargetState, wgpu::MultisampleState); 2],
    /// The frame's
    format: wgpu::TextureFormat,
    clipped: bool,
}

impl Made<'_> {
    /// The pipelines of `material`'s steps in `pass`
    fn steps(&self, material: Material, pass: Pass) -> Vec<wgpu::RenderPipeline> {
        let vertices = material.vertices();
        let attributes: Vec<Vec<wgpu::VertexAttribute>> = vertices.buffers.iter().map(attributes).collect();
        let buffers: Vec<Option<wgpu::VertexBufferLayout>> = vertices
            .buffers
            .iter()
            .zip(&attributes)
            .map(|(b, a)| Some(buffer(b, a)))
            .collect();
        let primitive = primitive(&vertices);
        // Its own overrides (a model's `TEXTURED`), and the clipping volume's where its module reads it
        let constants: Vec<(&'static str, f64)> = material
            .constants()
            .iter()
            .copied()
            .chain(material.clipped().then(|| crate::render::clip_constant(self.clipped)))
            .collect();

        material
            .steps(pass)
            .iter()
            .map(|step| match pass {
                // Into a scene's depth (its own target and format)
                Pass::Depth => crate::render::depth_pipeline(
                    self.device,
                    self.layout,
                    (self.module, step.vertex, step.fragment, self.clipped),
                    &buffers,
                    primitive,
                    // The 3D tiles' stand-ins sorted by the stencil in a scene's depth too
                    stencil(step.stencil),
                ),
                Pass::Pick => self.pipeline(step, (&buffers, primitive), &self.targets[1], &constants),
                // Into the layer's own targets (`Material::offscreen`): its colors, its depth or none
                Pass::Offscreen => {
                    let offscreen = material.offscreen();
                    let formats: Vec<wgpu::TextureFormat> = offscreen
                        .colors
                        .iter()
                        .map(|&format| isard_rhi::wgpu::memory::target_format(format))
                        .collect();

                    self.pipeline_into(
                        step,
                        (&buffers, primitive),
                        (
                            &formats,
                            offscreen.depth.map(isard_rhi::wgpu::memory::target_format),
                            wgpu::MultisampleState::default(),
                        ),
                        &constants,
                    )
                }
                Pass::Color | Pass::Lights => {
                    let frame = (
                        wgpu::ColorTargetState {
                            format: self.format,
                            ..self.targets[0].0.clone()
                        },
                        self.targets[0].1,
                    );

                    self.pipeline(step, (&buffers, primitive), &frame, &constants)
                }
            })
            .collect()
    }

    /// A step into the frame or the picking pass (`target`), the frame's depth tested
    fn pipeline(
        &self,
        step: &Step,
        vertices: (&[Option<wgpu::VertexBufferLayout>], wgpu::PrimitiveState),
        (target, multisample): &(wgpu::ColorTargetState, wgpu::MultisampleState),
        constants: &[(&'static str, f64)],
    ) -> wgpu::RenderPipeline {
        self.pipeline_into(
            step,
            vertices,
            (&[target.format], Some(isard_rhi::wgpu::device::DEPTH), *multisample),
            constants,
        )
    }

    /// A step into color attachments of `formats` and a depth of `depth`, if any
    fn pipeline_into(
        &self,
        step: &Step,
        (buffers, primitive): (&[Option<wgpu::VertexBufferLayout>], wgpu::PrimitiveState),
        (formats, depth, multisample): (
            &[wgpu::TextureFormat],
            Option<wgpu::TextureFormat>,
            wgpu::MultisampleState,
        ),
        constants: &[(&'static str, f64)],
    ) -> wgpu::RenderPipeline {
        let targets: Vec<Option<wgpu::ColorTargetState>> = formats
            .iter()
            .map(|&format| {
                Some(wgpu::ColorTargetState {
                    format,
                    blend: blend(step.blend),
                    write_mask: if step.colors {
                        wgpu::ColorWrites::ALL
                    } else {
                        wgpu::ColorWrites::empty()
                    },
                })
            })
            .collect();

        self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(self.label),
            layout: Some(self.layout),
            vertex: wgpu::VertexState {
                module: self.module,
                entry_point: Some(step.vertex),
                // The clipping volume tested by a vertex too (a point cloud's points: moved out, no `discard`)
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants,
                    ..Default::default()
                },
                buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module: self.module,
                entry_point: Some(step.fragment),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants,
                    ..Default::default()
                },
                targets: &targets,
            }),
            primitive,
            depth_stencil: depth.map(|format| wgpu::DepthStencilState {
                format,
                depth_write_enabled: Some(step.depth_write),
                depth_compare: Some(compare(step.compare)),
                stencil: stencil(step.stencil),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            multiview_mask: None,
            cache: None,
        })
    }
}
