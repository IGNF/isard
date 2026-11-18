//! The blocks' material (`Material::Blocks`, `extrusions.wgsl`): its pipelines in each pass, solid or translucent

use crate::render::shaders::{self, Shader};
use crate::render::{Clippable, Shared, shared::table};
use isard_core::draw::Pass;
use isard_core::mesh::shapes::Block;
use std::rc::Rc;

/// The attributes of a block's vertex: offset, centroid, feature, level, shade, along, roof
const ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32x2, 2 => Uint32, 3 => Float32, 4 => Float32, 5 => Float32, 6 => Float32x2
];
const _: () = assert!(size_of::<Block>() == 40);
/// The vertex buffer of the blocks' pipelines
const BUFFERS: [Option<wgpu::VertexBufferLayout<'static>>; 1] = [Some(wgpu::VertexBufferLayout {
    array_stride: size_of::<Block>() as u64,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &ATTRIBUTES,
})];

/// The blocks' pipelines, made with the first layer drawing them: solid, or translucent in two steps
pub struct Pipelines {
    /// Group 3: a batch's uniforms, the linked network's values, the batch's anchors on it
    pub layout: wgpu::BindGroupLayout,
    steps: Clippable<Steps>,
}

/// The pipelines of each pass, in turn
struct Steps {
    /// Tested and written, the blocks hiding one another
    solid: [wgpu::RenderPipeline; 1],
    /// Translucent: their depth, colors not written, then their colors only where the depth just drawn is
    translucent: [wgpu::RenderPipeline; 2],
    /// The picking pass's
    pick: [wgpu::RenderPipeline; 1],
    /// Their depth alone, into a scene's depth (the sun's map, the camera's)
    depth: [wgpu::RenderPipeline; 1],
    /// The lit windows at night, added on the faces drawn
    lights: [wgpu::RenderPipeline; 1],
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
        let module = shaders::module(device, &Shader::Extrusions);
        let pipeline_layout = shared.pipeline_layout(
            device,
            "extrusions",
            &[&shared.overlay_layout, &shared.features_layout, &layout],
        );
        let for_steps = device.clone();
        let targets = [false, true].map(|pick| (shared.color_target(pick), shared.multisample(pick)));
        let format = shared.format;
        let steps = Clippable::new(move |clipped| {
            Steps::new(&for_steps, (&module, &pipeline_layout), (&targets, format), clipped)
        });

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

    /// The pipelines drawing the blocks in `pass`, in turn; `clipped`, cut by the clipping volume
    pub(super) fn steps(&self, pass: Pass, translucent: bool, clipped: bool) -> &[wgpu::RenderPipeline] {
        let steps = self.steps.get(clipped);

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

impl Steps {
    /// The steps' pipelines, `clipped` cut by the clipping volume; `targets` the frame's and the picking pass's (color,
    /// multisampling), `format` the frame's
    fn new(
        device: &wgpu::Device,
        (module, pipeline_layout): (&wgpu::ShaderModule, &wgpu::PipelineLayout),
        (targets, format): (
            &[(wgpu::ColorTargetState, wgpu::MultisampleState); 2],
            wgpu::TextureFormat,
        ),
        clipped: bool,
    ) -> Self {
        // `pick`: into the picking pass, its depth tested and written, else the frame
        let pipeline = |write: bool, compare, write_mask, pick: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("extrusions"),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vertex"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &BUFFERS,
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(if pick { "fragment_pick" } else { "fragment" }),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[crate::render::clip_constant(clipped)],
                        ..Default::default()
                    },
                    targets: &[Some(wgpu::ColorTargetState {
                        write_mask,
                        ..targets[usize::from(pick)].0.clone()
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: crate::gpu::DEPTH,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(compare),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: targets[usize::from(pick)].1,
                multiview_mask: None,
                cache: None,
            })
        };
        let less_equal = wgpu::CompareFunction::LessEqual;

        let depth = crate::render::depth_pipeline(
            device,
            pipeline_layout,
            (module, "vertex", "fragment_clip_depth", clipped),
            &BUFFERS,
            wgpu::PrimitiveState::default(),
            wgpu::StencilState::default(),
        );

        let lights = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("extrusion lights"),
            layout: Some(pipeline_layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &BUFFERS,
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fragment_lights"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[crate::render::clip_constant(clipped)],
                    ..Default::default()
                },
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(crate::render::ADD),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(crate::render::lights_depth()),
            multisample: targets[0].1,
            multiview_mask: None,
            cache: None,
        });

        Self {
            depth: [depth],
            lights: [lights],
            solid: [pipeline(true, less_equal, wgpu::ColorWrites::ALL, false)],
            pick: [pipeline(true, less_equal, wgpu::ColorWrites::ALL, true)],
            translucent: [
                pipeline(true, less_equal, wgpu::ColorWrites::empty(), false),
                pipeline(false, wgpu::CompareFunction::Equal, wgpu::ColorWrites::ALL, false),
            ],
        }
    }
}
