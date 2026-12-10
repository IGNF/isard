//! The layers over the ground's group (1) on wgpu: its layout and the group of a layer's own, for the passes the layers
//! draw by hand. What it binds (an anchor, the relief's page table and pool, a draped raster's) is the scene's
//! (`isard_graphic_engine::renderer::overlay`).

use crate::render::Shared;
pub use isard_graphic_engine::renderer::overlay::Overlay;
use isard_rhi::wgpu::memory::GroupKey;

/// The group (1) of `overlay`: the anchor, the relief's page table and pool, the draped raster's, and the sampler, an
/// empty page table or pool where there is none; kept by the memory while what it binds lives
pub fn group(shared: &Shared, overlay: &Overlay) -> wgpu::BindGroup {
    let group = overlay.bindings();
    let uniforms = group
        .uniforms
        .unwrap_or_else(|| unreachable!("an overlay is described with its uniforms"));
    let key = GroupKey {
        kind: "overlay",
        layout: 0,
        own: uniforms.id(),
        owner: uniforms.object(),
        binds: group.objects,
    };

    shared.memory.group(key, |objects| {
        let view = |slot: usize, empty| {
            group.objects[slot]
                .and_then(|object| objects.view(object))
                .unwrap_or(empty)
        };
        let texture = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let entries = [
            wgpu::BindGroupEntry {
                binding: 0,
                resource: objects.buffer(uniforms).as_entire_binding(),
            },
            texture(1, view(0, &shared.empty_page)),
            texture(2, view(1, &shared.empty_heights)),
            texture(3, view(2, &shared.empty_page)),
            texture(4, view(3, &shared.empty_pool)),
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(&shared.linear),
            },
        ];

        shared.memory.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("overlay"),
            layout: &shared.overlay_layout,
            entries: &entries,
        })
    })
}

/// The layout of the overlays' group (1): the anchor, the page table, the relief's pool; the draped raster's page
/// table, its pool and its sampler
pub fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding, visibility, sample_type, view_dimension| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension,
            multisampled: false,
        },
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("overlay"),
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
            texture(
                1,
                wgpu::ShaderStages::VERTEX,
                wgpu::TextureSampleType::Uint,
                wgpu::TextureViewDimension::D2,
            ),
            texture(
                2,
                wgpu::ShaderStages::VERTEX,
                wgpu::TextureSampleType::Float { filterable: false },
                wgpu::TextureViewDimension::D2Array,
            ),
            texture(
                3,
                wgpu::ShaderStages::FRAGMENT,
                wgpu::TextureSampleType::Uint,
                wgpu::TextureViewDimension::D2,
            ),
            texture(
                4,
                wgpu::ShaderStages::FRAGMENT,
                wgpu::TextureSampleType::Float { filterable: true },
                wgpu::TextureViewDimension::D2Array,
            ),
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}
