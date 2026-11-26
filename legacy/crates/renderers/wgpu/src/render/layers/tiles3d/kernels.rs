//! The compute kernels on wgpu (`isard_core::draw::compute::Kernel`): a 3D tile's splats sorted back to front and
//! projected, from the scene's dispatches (`isard_scene::city::tiles3d::TileDraws::dispatches`), their pipelines made
//! from the same WGSL as Metal's; and the splats' material (`Material::Splats`), drawn from the scene's list. WebGPU and
//! native: the WebGL2 fallback, without compute, keeps its own splats (`splats`).

use super::materials;
use crate::layer::Encode;
use crate::render::Shared;
use crate::render::draw::steps::Steps;
use crate::render::shaders;
use isard_core::draw::Material;
use isard_core::draw::compute::{DispatchList, Dispatched, Kernel};
use std::rc::Rc;
use std::sync::LazyLock;

/// The splats' material
static MATERIALS: LazyLock<Vec<Material>> = LazyLock::new(|| vec![Material::Splats]);
/// Drawn off the frame, then laid over it
static ALONE: LazyLock<Vec<Material>> = LazyLock::new(|| vec![Material::SplatsAlone]);
static LAID: LazyLock<Vec<Material>> = LazyLock::new(|| vec![Material::SplatsCompose]);

/// The kernels' pipelines and the layouts of their groups, made with the first 3D Tiles layer
pub struct Kernels {
    /// Group 2 of the sort: its uniforms, the bins, each splat's bin, their order (bindings 3 to 6)
    pub sort_layout: wgpu::BindGroupLayout,
    /// Group 2 of the projection: their order, those projected (bindings 7, 8)
    pub projection_layout: wgpu::BindGroupLayout,
    /// Group 3: the splats' data (binding 1)
    pub data_layout: wgpu::BindGroupLayout,
    /// The kernels' pipelines, plain and cut by the clipping volume (`Kernel::clipped`)
    pipelines: crate::render::Clippable<Vec<(Kernel, wgpu::ComputePipeline)>>,
    /// The splats' material, drawn from the scene's list
    pub(crate) steps: Steps,
    /// Group 3 of the splats drawn off the frame: the scene's depth (binding 2, `Bindings::SplatsAlone`)
    pub depth_layout: wgpu::BindGroupLayout,
    /// Group 0 of their target laid over the frame (binding 1, `Bindings::SplatsCompose`)
    pub laid_layout: wgpu::BindGroupLayout,
    /// Group 2 of the splats drawn off the frame, which read nothing there. WebGPU allows a missing group in a
    /// pipeline layout, but Firefox refuses it, so the hole is an empty group.
    pub empty_group: wgpu::BindGroup,
    /// `Material::SplatsAlone` and `Material::SplatsCompose`, from their descriptions
    pub(crate) alone: Steps,
    pub(crate) laid: Steps,
}

impl Kernels {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Self {
        let materials = materials::Pipelines::of(device, queue, shared);
        let buffer = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let storage = |read_only| wgpu::BufferBindingType::Storage { read_only };
        let sort_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("3d tiles splats sort"),
            entries: &[
                buffer(3, wgpu::BufferBindingType::Uniform),
                buffer(4, storage(false)),
                buffer(5, storage(false)),
                buffer(6, storage(false)),
            ],
        });
        let projection_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("3d tiles splats projection"),
            entries: &[buffer(7, storage(true)), buffer(8, storage(false))],
        });
        let data_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("3d tiles splats data"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Uint,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let layer_layout = materials.layer_layout.clone();
        let module = shaders::module(device, &Kernel::SplatsProject.shader());
        let sort_pipeline = shared.pipeline_layout(
            device,
            "3d tiles splats sort",
            &[&layer_layout, &sort_layout, &data_layout],
        );
        let projection_pipeline = shared.pipeline_layout(
            device,
            "3d tiles splats projection",
            &[&layer_layout, &projection_layout, &data_layout],
        );
        let for_kernels = device.clone();
        let pipelines = crate::render::Clippable::new(move |clipped| {
            Kernel::ALL
                .iter()
                .map(|&kernel| {
                    let constants = [crate::render::clip_constant(clipped && kernel.clipped())];

                    (
                        kernel,
                        for_kernels.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                            label: Some(kernel.entry()),
                            layout: Some(if kernel == Kernel::SplatsProject {
                                &projection_pipeline
                            } else {
                                &sort_pipeline
                            }),
                            module: &module,
                            entry_point: Some(kernel.entry()),
                            compilation_options: wgpu::PipelineCompilationOptions {
                                constants: &constants,
                                ..Default::default()
                            },
                            cache: None,
                        }),
                    )
                })
                .collect()
        });
        let draw_layout = shared.pipeline_layout(
            device,
            "3d tiles splats",
            &[&materials.layer_layout, &materials.tile_layout, &data_layout],
        );
        let (alone, laid, (depth_layout, laid_layout, empty_group)) = drawn_alone(device, shared, &materials);

        Self {
            steps: Steps::new(device, shared, draw_layout, ("3d tiles splats", &MATERIALS)),
            alone,
            laid,
            depth_layout,
            laid_layout,
            empty_group,
            sort_layout,
            projection_layout,
            data_layout,
            pipelines,
        }
    }

    /// The engine's, made with its first 3D Tiles layer
    pub fn of(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Rc<Self> {
        shared
            .materials
            .kernels
            .get_or_init(|| Rc::new(Self::new(device, queue, shared)))
            .clone()
    }
}

/// `list`'s dispatches recorded into a compute pass in turn: each kernel's pipeline, the view (group 0), its groups
/// (`dispatched`: the layer's slot of uniforms at 1, the sort's or the projection's at 2, the splats' data at 3)
pub fn encode(pass: &mut wgpu::ComputePass<'_>, (list, dispatched): (&DispatchList, &dyn Dispatched), encode: &Encode) {
    let Some(kernels) = encode.shared.materials.kernels.get() else {
        return;
    };
    let pipelines = kernels.pipelines.get(encode.clipped);

    pass.set_bind_group(0, encode.view_group, &[]);
    for dispatch in list.iter() {
        let (Some(groups), Some((_, pipeline))) = (
            dispatched.groups(dispatch),
            pipelines.iter().find(|(kernel, _)| *kernel == dispatch.kernel),
        ) else {
            continue;
        };
        let [layer, second, data] = &groups;
        let second = if dispatch.kernel == Kernel::SplatsProject {
            crate::render::draw::groups::splats_projection(encode.shared, second)
        } else {
            crate::render::draw::groups::splats_sort(encode.shared, second)
        };
        let (Some(layer_group), Some(second)) =
            (crate::render::draw::groups::tiles3d_layer(encode.shared, layer), second)
        else {
            continue;
        };
        let data = crate::render::draw::groups::splats_data(encode.shared, &kernels.data_layout, data);
        let [x, y, z] = dispatch.workgroups;

        pass.set_pipeline(pipeline);
        pass.set_bind_group(1, &layer_group, &[layer.offset.unwrap_or(0)]);
        pass.set_bind_group(2, &second, &[]);
        pass.set_bind_group(3, &data, &[]);
        pass.dispatch_workgroups(x, y, z);
    }
}

/// The splats drawn off the frame (`Material::SplatsAlone`: the layer's group, an empty one, the scene's depth) and
/// their target laid over it (`Material::SplatsCompose`: its own group at 0); and the layouts of the depth's and the
/// target's groups, and the empty group
fn drawn_alone(
    device: &wgpu::Device,
    shared: &Shared,
    materials: &materials::Pipelines,
) -> (
    Steps,
    Steps,
    (wgpu::BindGroupLayout, wgpu::BindGroupLayout, wgpu::BindGroup),
) {
    let texture = |binding, label| {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(label),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        })
    };
    let depth_layout = texture(2, "3d tiles splats scene depth");
    let laid_layout = texture(1, "3d tiles splats laid over");
    let empty_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("3d tiles splats empty"),
        entries: &[],
    });
    let empty_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("3d tiles splats empty"),
        layout: &empty_layout,
        entries: &[],
    });
    // The view, the layer, nothing at 2, the scene's depth
    let alone_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("3d tiles splats alone"),
        bind_group_layouts: &[
            Some(&shared.view_layout),
            Some(&materials.layer_layout),
            Some(&empty_layout),
            Some(&depth_layout),
        ],
        immediate_size: 0,
    });
    // Over the screen, no view: its group at 0
    let laid_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("3d tiles splats laid over"),
        bind_group_layouts: &[Some(&laid_layout)],
        immediate_size: 0,
    });

    (
        Steps::new(device, shared, alone_layout, ("3d tiles splats alone", &ALONE)),
        Steps::new(
            device,
            shared,
            laid_pipeline_layout,
            ("3d tiles splats laid over", &LAID),
        ),
        (depth_layout, laid_layout, empty_group),
    )
}
