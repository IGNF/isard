//! The blocks' material (`Material::Blocks`, `extrusions.wgsl`): its pipelines in each pass, solid or translucent. An
//! extrusion layer's (`Pipelines`, with the layout of a batch's group) and a vector style's (the vector tiles'
//! groups, `vectors::Pipelines` making them) are the same steps of two shaders (`Steps`)

use crate::render::shaders::{self, Shader};
use crate::render::{Clippable, Shared, shared::table};
use isard_core::draw::material::{self, Blend, Compare, Step, Vertices};
use isard_core::draw::{Blocks, Material, Pass};
use std::rc::Rc;

/// A material's vertices (`isard_core::draw::material::Vertices`) as wgpu takes their attributes
fn attributes(vertices: &Vertices) -> Vec<wgpu::VertexAttribute> {
    vertices
        .attributes
        .iter()
        .map(|a| wgpu::VertexAttribute {
            format: match a.format {
                material::Format::Float32 => wgpu::VertexFormat::Float32,
                material::Format::Float32x2 => wgpu::VertexFormat::Float32x2,
                material::Format::Uint32 => wgpu::VertexFormat::Uint32,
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
    }
}

/// A step's depth test
const fn compare(compare: Compare) -> wgpu::CompareFunction {
    match compare {
        Compare::LessEqual => wgpu::CompareFunction::LessEqual,
        Compare::Equal => wgpu::CompareFunction::Equal,
    }
}

/// An extrusion layer's blocks' pipelines (`Blocks::Batches`), made with the first layer drawing them
pub struct Pipelines {
    /// Group 3: a batch's uniforms, the linked network's values, the batch's anchors on it
    pub layout: wgpu::BindGroupLayout,
    pub(super) steps: Steps,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("extrusions"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                table::layout_entry(1),
                table::layout_entry(2),
            ],
        });
        let pipeline_layout = shared.pipeline_layout(
            device,
            "extrusions",
            &[&shared.overlay_layout, &shared.features_layout, &layout],
        );
        let module = shaders::module(device, &Shader::Extrusions);
        let steps = Steps::new(
            device,
            shared,
            (module, pipeline_layout),
            ("extrusions", Blocks::Batches),
        );

        Self { layout, steps }
    }

    /// The blocks' pipelines of the engine, made with its first layer drawing them
    pub fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .materials
            .blocks
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// The pipelines of a shader of blocks in each pass, in turn, plain and cut by the clipping volume
pub struct Steps(Clippable<PassSteps>);

/// The pipelines of each pass, in turn (`Material::steps`)
struct PassSteps {
    solid: Vec<wgpu::RenderPipeline>,
    translucent: Vec<wgpu::RenderPipeline>,
    pick: Vec<wgpu::RenderPipeline>,
    depth: Vec<wgpu::RenderPipeline>,
    lights: Vec<wgpu::RenderPipeline>,
}

impl Steps {
    /// The steps of `module` (`extrusions.wgsl` after the declarations of whose blocks they are), its groups those of
    /// `pipeline_layout`; the clipped ones made when first drawn
    pub fn new(
        device: &wgpu::Device,
        shared: &Shared,
        (module, pipeline_layout): (wgpu::ShaderModule, wgpu::PipelineLayout),
        (label, source): (&'static str, Blocks),
    ) -> Self {
        let device = device.clone();
        let targets = [false, true].map(|pick| (shared.color_target(pick), shared.multisample(pick)));
        let format = shared.format;

        Self(Clippable::new(move |clipped| {
            PassSteps::new(
                &device,
                (&module, &pipeline_layout, label),
                (&targets, format),
                (source, clipped),
            )
        }))
    }

    /// The pipelines drawing the blocks in `pass`, in turn; `clipped`, cut by the clipping volume
    pub(super) fn get(&self, pass: Pass, translucent: bool, clipped: bool) -> &[wgpu::RenderPipeline] {
        let steps = self.0.get(clipped);

        match pass {
            // Depth first: then each pixel is colored by its nearest face only
            Pass::Color if translucent => &steps.translucent,
            Pass::Color => &steps.solid,
            Pass::Depth => &steps.depth,
            Pass::Lights => &steps.lights,
            Pass::Pick => &steps.pick,
        }
    }
}

impl PassSteps {
    /// The pipelines of the steps of the blocks of `source` (`isard_core::draw::material`), `clipped` cut by the
    /// clipping volume; `targets` the frame's and the picking pass's (color, multisampling), `format` the frame's
    fn new(
        device: &wgpu::Device,
        (module, pipeline_layout, label): (&wgpu::ShaderModule, &wgpu::PipelineLayout, &str),
        (targets, format): (
            &[(wgpu::ColorTargetState, wgpu::MultisampleState); 2],
            wgpu::TextureFormat,
        ),
        (source, clipped): (Blocks, bool),
    ) -> Self {
        let material = |translucent| Material::Blocks { translucent, source };
        let vertices = material(false).vertices();
        let attributes = attributes(&vertices);
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: u64::from(vertices.stride),
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        })];
        let constants = [crate::render::clip_constant(clipped)];
        // A step into the frame (`pick`: into the picking pass), the frame's depth tested
        let pipeline = |step: &Step, (target, multisample): &(wgpu::ColorTargetState, wgpu::MultisampleState)| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(step.vertex),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(step.fragment),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &constants,
                        ..Default::default()
                    },
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target.format,
                        blend: blend(step.blend),
                        write_mask: if step.colors {
                            wgpu::ColorWrites::ALL
                        } else {
                            wgpu::ColorWrites::empty()
                        },
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: crate::gpu::DEPTH,
                    depth_write_enabled: Some(step.depth_write),
                    depth_compare: Some(compare(step.compare)),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: *multisample,
                multiview_mask: None,
                cache: None,
            })
        };
        let frame = (
            wgpu::ColorTargetState {
                format,
                ..targets[0].0.clone()
            },
            targets[0].1,
        );
        let steps = |pass, translucent, target: &(wgpu::ColorTargetState, wgpu::MultisampleState)| {
            material(translucent)
                .steps(pass)
                .iter()
                .map(|step| pipeline(step, target))
                .collect::<Vec<_>>()
        };
        // Into a scene's depth (its own target and format)
        let depth = material(false)
            .steps(Pass::Depth)
            .iter()
            .map(|step| {
                crate::render::depth_pipeline(
                    device,
                    pipeline_layout,
                    (module, step.vertex, step.fragment, clipped),
                    &buffers,
                    wgpu::PrimitiveState::default(),
                    wgpu::StencilState::default(),
                )
            })
            .collect();

        Self {
            solid: steps(Pass::Color, false, &frame),
            translucent: steps(Pass::Color, true, &frame),
            pick: steps(Pass::Pick, false, &targets[1]),
            depth,
            lights: steps(Pass::Lights, false, &frame),
        }
    }
}
