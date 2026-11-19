//! The blocks' material (`Material::Blocks`, `extrusions.wgsl`): its pipelines in each pass, solid or translucent. An
//! extrusion layer's (`Pipelines`, with the layout of a batch's group) and a vector style's (the vector tiles'
//! groups, `vectors::Pipelines` making them) are the same steps of two shaders (`Steps`)

use crate::render::shaders::{self, Shader};
use crate::render::{Clippable, Shared, shared::table};
use isard_core::city::extrusion::Block;
use isard_core::draw::Pass;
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
        let steps = Steps::new(device, shared, (module, pipeline_layout), "extrusions");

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

/// The pipelines of each pass, in turn
struct PassSteps {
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

impl Steps {
    /// The steps of `module` (`extrusions.wgsl` after the declarations of whose blocks they are), its groups those of
    /// `pipeline_layout`; the clipped ones made when first drawn
    pub fn new(
        device: &wgpu::Device,
        shared: &Shared,
        (module, pipeline_layout): (wgpu::ShaderModule, wgpu::PipelineLayout),
        label: &'static str,
    ) -> Self {
        let device = device.clone();
        let targets = [false, true].map(|pick| (shared.color_target(pick), shared.multisample(pick)));
        let format = shared.format;

        Self(Clippable::new(move |clipped| {
            PassSteps::new(&device, (&module, &pipeline_layout, label), (&targets, format), clipped)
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
    /// The steps' pipelines, `clipped` cut by the clipping volume; `targets` the frame's and the picking pass's (color,
    /// multisampling), `format` the frame's
    fn new(
        device: &wgpu::Device,
        (module, pipeline_layout, label): (&wgpu::ShaderModule, &wgpu::PipelineLayout, &str),
        (targets, format): (
            &[(wgpu::ColorTargetState, wgpu::MultisampleState); 2],
            wgpu::TextureFormat,
        ),
        clipped: bool,
    ) -> Self {
        // `pick`: into the picking pass, its depth tested and written, else the frame
        let pipeline = |write: bool, compare, write_mask, pick: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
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
            label: Some(label),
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
