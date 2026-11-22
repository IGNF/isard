//! A material's pipelines on wgpu, made from its description alone (`isard_core::draw::material`): in each pass it
//! takes part in, a pipeline per step, in turn; its vertices, depth, stencil, colors and blending as the step says.
//! Each material's module is its own (`Material::shader`); the groups are the pipeline layout's of whose materials they
//! are (an extrusion layer's, the vector tiles')

use crate::render::shaders;
use crate::render::{Clippable, Shared};
use isard_core::draw::material::{
    self, Blend, Compare, MASK_COUNT, MASK_KEPT, Rate, Stencil, Step, Topology, VertexBuffer, Vertices, Winding,
};
use isard_core::draw::{Material, Pass};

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
                        .map(|&format| crate::render::draw::memory::target_format(format))
                        .collect();

                    self.pipeline_into(
                        step,
                        (&buffers, primitive),
                        (
                            &formats,
                            offscreen.depth.map(crate::render::draw::memory::target_format),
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
            (&[target.format], Some(crate::gpu::DEPTH), *multisample),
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

/// How a material's vertices make triangles, and the faces it leaves out
pub fn primitive(vertices: &Vertices) -> wgpu::PrimitiveState {
    wgpu::PrimitiveState {
        topology: match vertices.topology {
            Topology::Triangles => wgpu::PrimitiveTopology::TriangleList,
            Topology::Strip => wgpu::PrimitiveTopology::TriangleStrip,
            Topology::Lines => wgpu::PrimitiveTopology::LineList,
            Topology::LineStrip => wgpu::PrimitiveTopology::LineStrip,
            Topology::Points => wgpu::PrimitiveTopology::PointList,
        },
        front_face: match vertices.front {
            Winding::Counterclockwise => wgpu::FrontFace::Ccw,
            Winding::Clockwise => wgpu::FrontFace::Cw,
        },
        cull_mode: vertices.cull.then_some(wgpu::Face::Back),
        ..Default::default()
    }
}

/// A material's vertex buffer, its `attributes` those of `vertices` (`attributes`)
pub fn buffer<'a>(vertices: &VertexBuffer, attributes: &'a [wgpu::VertexAttribute]) -> wgpu::VertexBufferLayout<'a> {
    wgpu::VertexBufferLayout {
        array_stride: u64::from(vertices.stride),
        step_mode: match vertices.rate {
            Rate::Vertex => wgpu::VertexStepMode::Vertex,
            Rate::Instance => wgpu::VertexStepMode::Instance,
        },
        attributes,
    }
}

/// A material's vertex buffer (`isard_core::draw::material::VertexBuffer`) as wgpu takes its attributes
pub fn attributes(vertices: &VertexBuffer) -> Vec<wgpu::VertexAttribute> {
    vertices
        .attributes
        .iter()
        .map(|a| wgpu::VertexAttribute {
            format: match a.format {
                material::Format::Float32 => wgpu::VertexFormat::Float32,
                material::Format::Float32x2 => wgpu::VertexFormat::Float32x2,
                material::Format::Float32x3 => wgpu::VertexFormat::Float32x3,
                material::Format::Float32x4 => wgpu::VertexFormat::Float32x4,
                material::Format::Uint32 => wgpu::VertexFormat::Uint32,
                material::Format::Uint16x4 => wgpu::VertexFormat::Uint16x4,
                material::Format::Unorm16x4 => wgpu::VertexFormat::Unorm16x4,
                material::Format::Uint32x2 => wgpu::VertexFormat::Uint32x2,
                material::Format::Unorm16x2 => wgpu::VertexFormat::Unorm16x2,
                material::Format::Unorm8x4 => wgpu::VertexFormat::Unorm8x4,
                material::Format::Uint16x2 => wgpu::VertexFormat::Uint16x2,
                material::Format::Float16x2 => wgpu::VertexFormat::Float16x2,
            },
            offset: u64::from(a.offset),
            shader_location: a.location,
        })
        .collect()
}

/// A step's blending (`isard_core::draw::material::Blend`)
const fn blend(blend: Blend) -> Option<wgpu::BlendState> {
    match blend {
        Blend::Replace => None,
        Blend::Alpha => Some(crate::render::BLEND),
        Blend::Add => Some(crate::render::ADD),
        Blend::Sum => Some(wgpu::BlendState { color: SUM, alpha: SUM }),
        Blend::Premultiplied => Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        Blend::Multiply => Some(crate::render::MULTIPLY),
        // The alpha written, the colors kept
        Blend::Transparent => Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        }),
    }
}

/// Added, alpha too (`Blend::Sum`)
const SUM: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::One,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Add,
};

/// A step's depth test
const fn compare(compare: Compare) -> wgpu::CompareFunction {
    match compare {
        Compare::Always => wgpu::CompareFunction::Always,
        Compare::Less => wgpu::CompareFunction::Less,
        Compare::LessEqual => wgpu::CompareFunction::LessEqual,
        Compare::Equal => wgpu::CompareFunction::Equal,
        Compare::Greater => wgpu::CompareFunction::Greater,
    }
}

/// A step's stencil (`isard_core::draw::material::Stencil`)
pub(crate) fn stencil(stencil: Stencil) -> wgpu::StencilState {
    let face = |compare, (fail_op, depth_fail_op, pass_op)| wgpu::StencilFaceState {
        compare,
        fail_op,
        depth_fail_op,
        pass_op,
    };
    let both = |front, back| wgpu::StencilState {
        front,
        back,
        read_mask: 0xff,
        write_mask: 0xff,
    };
    let keep = wgpu::StencilOperation::Keep;
    let zero = wgpu::StencilOperation::Zero;

    match stencil {
        Stencil::None => wgpu::StencilState::default(),
        // z-fail: the front faces behind the ground take one away, the back ones add one
        Stencil::Count => both(
            face(
                wgpu::CompareFunction::Always,
                (keep, wgpu::StencilOperation::DecrementWrap, keep),
            ),
            face(
                wgpu::CompareFunction::Always,
                (keep, wgpu::StencilOperation::IncrementWrap, keep),
            ),
        ),
        Stencil::Counted => {
            let counted = face(wgpu::CompareFunction::NotEqual, (zero, zero, zero));

            both(counted, counted)
        }
        Stencil::Once => {
            let once = face(
                wgpu::CompareFunction::NotEqual,
                (keep, keep, wgpu::StencilOperation::Replace),
            );

            both(once, once)
        }
        // Where the draw's reference is at least the finest level drawn there, which it then holds (or not: the
        // points over the tiles)
        Stencil::Level | Stencil::Leveled => {
            let level = face(
                wgpu::CompareFunction::GreaterEqual,
                (keep, keep, wgpu::StencilOperation::Replace),
            );

            wgpu::StencilState {
                write_mask: if stencil == Stencil::Level { 0xff } else { 0 },
                ..both(level, level)
            }
        }
        // The draw's reference written where it passes the depth test; drawn where the stencil holds it
        Stencil::Mark => {
            let mark = face(
                wgpu::CompareFunction::Always,
                (keep, keep, wgpu::StencilOperation::Replace),
            );

            both(mark, mark)
        }
        Stencil::Marked => {
            let marked = face(wgpu::CompareFunction::Equal, (keep, keep, keep));

            wgpu::StencilState {
                write_mask: 0,
                ..both(marked, marked)
            }
        }
        // A raster mask's bits: its rings inverting the low one, its box joining it into the high one, the cover
        // where the high one equals the draw's reference
        Stencil::MaskCount => {
            let count = face(
                wgpu::CompareFunction::Always,
                (keep, keep, wgpu::StencilOperation::Invert),
            );

            wgpu::StencilState {
                read_mask: u32::from(MASK_COUNT),
                write_mask: u32::from(MASK_COUNT),
                ..both(count, count)
            }
        }
        Stencil::MaskJoin => {
            let join = face(
                wgpu::CompareFunction::NotEqual,
                (keep, keep, wgpu::StencilOperation::Replace),
            );

            wgpu::StencilState {
                read_mask: u32::from(MASK_COUNT),
                write_mask: u32::from(MASK_COUNT | MASK_KEPT),
                ..both(join, join)
            }
        }
        Stencil::MaskCleared => {
            let cleared = face(wgpu::CompareFunction::Equal, (keep, keep, keep));

            wgpu::StencilState {
                read_mask: u32::from(MASK_KEPT),
                write_mask: 0,
                ..both(cleared, cleared)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_without_a_stencil_leaves_it_as_wgpu_does() {
        assert_eq!(stencil(Stencil::None), wgpu::StencilState::default());
    }
}
