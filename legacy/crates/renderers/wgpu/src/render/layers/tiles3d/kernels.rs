//! The compute kernels on wgpu (`isard_graphic_engine::renderer::compute::Kernel`): a 3D tile's splats sorted back to front and
//! projected, from the scene's dispatches (`isard_scene::city::tiles3d::TileDraws::dispatches`), their pipelines made
//! from the same WGSL as Metal's, and the groups they bind. The splats themselves are drawn from the scene's list by
//! `render::draw`.

use crate::layer::Encode;
use crate::render::Shared;
use crate::render::shaders;
use isard_graphic_engine::renderer::compute::{DispatchList, Dispatched, Kernel};
use isard_rhi::memory::Group;
use isard_rhi::wgpu::memory::{GroupKey, Objects};
use isard_scene::city::tiles3d::TILE_UNIFORMS;

/// The kernels' pipelines and the layouts of their groups, made with the first 3D Tiles layer
pub struct Kernels {
    /// Group 1: the tiles' uniforms (a dynamic offset), the layer's, the drape's pool, the sampler
    layer_layout: wgpu::BindGroupLayout,
    /// The sampler of the drape: linear, mipmapped
    sampler: wgpu::Sampler,
    /// Group 2 of the sort: its uniforms, the bins, each splat's bin, their order (bindings 3 to 6)
    sort_layout: wgpu::BindGroupLayout,
    /// Group 2 of the projection: their order, those projected (bindings 7, 8)
    projection_layout: wgpu::BindGroupLayout,
    /// Group 3: the splats' data (binding 1)
    data_layout: wgpu::BindGroupLayout,
    /// The kernels' pipelines, plain and cut by the clipping volume (`Kernel::clipped`)
    pipelines: crate::render::Clippable<Vec<(Kernel, wgpu::ComputePipeline)>>,
}

impl Kernels {
    pub(super) fn new(device: &wgpu::Device, shared: &Shared) -> Self {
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
        let layer_layout = layer_layout(device);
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
        Self {
            layer_layout,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("3d tiles"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
            sort_layout,
            projection_layout,
            data_layout,
            pipelines,
        }
    }
}

/// `list`'s dispatches recorded into a compute pass in turn: each kernel's pipeline, the view (group 0), its groups
/// (`dispatched`: the layer's slot of uniforms at 1, the sort's or the projection's at 2, the splats' data at 3)
pub fn encode(pass: &mut wgpu::ComputePass<'_>, (list, dispatched): (&DispatchList, &dyn Dispatched), encode: &Encode) {
    let Some(kernels) = encode.shared.tiles3d.get().map(|pipelines| &pipelines.kernels) else {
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
            splats_projection(encode.shared, kernels, second)
        } else {
            splats_sort(encode.shared, kernels, second)
        };
        let (Some(layer_group), Some(second)) = (tiles3d_layer(encode.shared, kernels, layer), second) else {
            continue;
        };
        let data = splats_data(encode.shared, &kernels.data_layout, data);
        let [x, y, z] = dispatch.workgroups;

        pass.set_pipeline(pipeline);
        pass.set_bind_group(1, &layer_group, &[layer.offset.unwrap_or(0)]);
        pass.set_bind_group(2, &second, &[]);
        pass.set_bind_group(3, &data, &[]);
        pass.dispatch_workgroups(x, y, z);
    }
}

/// The layout of the layer's group (1)
fn layer_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let uniform = |binding, dynamic| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: crate::render::UNIFORM_STAGES,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: wgpu::BufferSize::new(if dynamic { TILE_UNIFORMS } else { 0 }),
        },
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("3d tiles"),
        entries: &[
            uniform(0, true),
            uniform(1, false),
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// A texture of a group
fn texture(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    }
}

/// A group's table, which the dispatch never leaves empty
fn table<'a>(objects: &'a Objects, group: &Group, slot: usize) -> &'a wgpu::TextureView {
    group.objects[slot]
        .and_then(|object| objects.view(object))
        .unwrap_or_else(|| unreachable!("a described group's tables are alive"))
}

/// A group of `layout` binding `entries`
fn create(
    shared: &Shared,
    kind: &'static str,
    layout: &wgpu::BindGroupLayout,
    entries: &[wgpu::BindGroupEntry],
) -> wgpu::BindGroup {
    shared.memory.device().create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(kind),
        layout,
        entries,
    })
}

/// The key of a group of tables or buffers alone, kept by `owner`
fn key(kind: &'static str, group: &Group, owner: isard_rhi::memory::Object) -> GroupKey {
    GroupKey {
        kind,
        layout: 0,
        own: u32::MAX,
        owner,
        binds: group.objects,
    }
}

/// A 3D tile's layer group (1): its slot of the tiles' uniforms (a dynamic offset), the layer's uniforms, the draped
/// raster's pool (the empty one without), the sampler
fn tiles3d_layer(shared: &Shared, kernels: &Kernels, group: &Group) -> Option<wgpu::BindGroup> {
    let uniforms = group.uniforms?;

    let key = GroupKey {
        own: uniforms.id(),
        ..key("3d tiles", group, uniforms.object())
    };

    Some(shared.memory.group(key, |objects| {
        let layer = group.objects[0]
            .and_then(|object| objects.buffer_of(object))
            .unwrap_or_else(|| unreachable!("a 3D Tiles layer's uniforms are alive"));
        let pool = group.objects[1]
            .and_then(|object| objects.view(object))
            .unwrap_or(&shared.empty_pool);
        let entries = [
            wgpu::BindGroupEntry {
                binding: 0,
                resource: match group.offset {
                    Some(_) => wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: objects.buffer(uniforms),
                        offset: 0,
                        size: wgpu::BufferSize::new(TILE_UNIFORMS),
                    }),
                    None => objects.buffer(uniforms).as_entire_binding(),
                },
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: layer.as_entire_binding(),
            },
            texture(2, pool),
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(&kernels.sampler),
            },
        ];

        create(shared, "3d tiles", &kernels.layer_layout, &entries)
    }))
}

/// A buffer of a group of the kernels, bound at `binding`
fn buffer<'a>(objects: &'a Objects, group: &Group, (slot, binding): (usize, u32)) -> wgpu::BindGroupEntry<'a> {
    let buffer = group.objects[slot]
        .and_then(|object| objects.buffer_of(object))
        .unwrap_or_else(|| unreachable!("a splats' buffers are alive"));

    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

/// A 3D tile's splats' sort (group 2: its uniforms, the bins, each splat's bin, their order: bindings 3 to 6), kept by
/// its uniforms' buffer
fn splats_sort(shared: &Shared, kernels: &Kernels, group: &Group) -> Option<wgpu::BindGroup> {
    let owner = group.objects[2]?;

    Some(
        shared
            .memory
            .group(key("3d tiles splats sort", group, owner), |objects| {
                let entries = [
                    buffer(objects, group, (2, 3)),
                    buffer(objects, group, (3, 4)),
                    buffer(objects, group, (4, 5)),
                    buffer(objects, group, (5, 6)),
                ];

                create(shared, "3d tiles splats sort", &kernels.sort_layout, &entries)
            }),
    )
}

/// A 3D tile's splats' projection (group 2: their order, those projected: bindings 7, 8), kept by their projection
fn splats_projection(shared: &Shared, kernels: &Kernels, group: &Group) -> Option<wgpu::BindGroup> {
    let owner = group.objects[7]?;

    Some(
        shared
            .memory
            .group(key("3d tiles splats projection", group, owner), |objects| {
                let entries = [buffer(objects, group, (6, 7)), buffer(objects, group, (7, 8))];

                create(
                    shared,
                    "3d tiles splats projection",
                    &kernels.projection_layout,
                    &entries,
                )
            }),
    )
}

/// A 3D tile's splats' data (group 3, binding 1: a table of `Rgba32Uint` texels, `layout`), kept by it
fn splats_data(shared: &Shared, layout: &wgpu::BindGroupLayout, group: &Group) -> wgpu::BindGroup {
    let owner = group.objects[0].unwrap_or_else(|| unreachable!("a described group's tables are alive"));

    shared
        .memory
        .group(key("3d tiles splats data", group, owner), |objects| {
            create(
                shared,
                "3d tiles splats data",
                layout,
                &[texture(1, table(objects, group, 0))],
            )
        })
}
