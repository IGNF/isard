//! The 3D tiles' materials on wgpu (`Material::Tiles3d`, `Material::TilePoints`): their groups' layouts and the
//! pipelines made from their description, natively and in the browser; what a group binds where a tile has nothing (a
//! white texel, transparent colors). The scene lists the draws (`isard_scene::city::tiles3d`), `render::draw` encodes
//! them; the splats are the layer's own pass (`splats`), on the same layer's group.

#![cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        dead_code,
        reason = "made by the 3D Tiles layer, in WebAssembly only until it loads natively"
    )
)]

use crate::render::Shared;
use crate::render::draw::steps::Steps;
use isard_core::draw::Material;
use isard_core::draw::material::ModelPart;
use isard_scene::city::tiles3d::TileUniforms;
use std::sync::LazyLock;

/// The tiles' materials: with features or not, textured or not, in the frame; their lit windows, picking and depth;
/// their points
static MATERIALS: LazyLock<Vec<Material>> = LazyLock::new(|| {
    let mut materials = Vec::new();

    for featured in [false, true] {
        for textured in [false, true] {
            materials.push(Material::Tiles3d {
                featured,
                textured,
                part: ModelPart::Seen,
            });
        }
        for part in [ModelPart::Lit, ModelPart::All, ModelPart::Shadow] {
            materials.push(Material::Tiles3d {
                featured,
                textured: false,
                part,
            });
        }
    }
    materials.push(Material::TilePoints);

    materials
});

/// The pipelines of the engine's 3D Tiles layers, made with the first, the layouts of their groups and what they bind
/// where a tile has nothing
pub struct Pipelines {
    /// Group 1: the tiles' uniforms (a dynamic offset), the layer's, the drape's pool, the sampler
    pub layer_layout: wgpu::BindGroupLayout,
    /// Group 2: a tile's features' colors and drape table (bindings 1 and 2)
    pub tile_layout: wgpu::BindGroupLayout,
    /// Group 3: a primitive's image (binding 1)
    pub image_layout: wgpu::BindGroupLayout,
    /// The group of an untextured primitive (a white texel), of a tile without colors nor drape
    pub white: wgpu::BindGroup,
    pub no_tile: wgpu::BindGroup,
    /// The colors of a tile without its own: one transparent texel (the layer's color)
    pub no_colors: wgpu::TextureView,
    /// The sampler of the images and the drape: linear, mipmapped
    pub sampler: wgpu::Sampler,
    pub(crate) steps: Steps,
}

impl Pipelines {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Self {
        let [layer_layout, tile_layout, image_layout] = group_layouts(device);
        let pipeline_layout = shared.pipeline_layout(device, "3d tiles", &[&layer_layout, &tile_layout, &image_layout]);
        let white = texel(device, queue, "white", [255; 4]);
        let no_colors = texel(device, queue, "no colors", [0; 4]);
        let no_tile = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("3d tiles, no tile"),
            layout: &tile_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&no_colors),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&shared.empty_page),
                },
            ],
        });

        Self {
            white: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("3d tiles, white"),
                layout: &image_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&white),
                }],
            }),
            no_tile,
            no_colors,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("3d tiles"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
            steps: Steps::new(device, shared, pipeline_layout, ("3d tiles", &MATERIALS)),
            layer_layout,
            tile_layout,
            image_layout,
        }
    }

    /// The engine's, made with its first 3D Tiles layer
    pub fn of(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> std::rc::Rc<Self> {
        shared
            .materials
            .tiles3d
            .get_or_init(|| std::rc::Rc::new(Self::new(device, queue, shared)))
            .clone()
    }
}

/// The layouts of groups 1 to 3
fn group_layouts(device: &wgpu::Device) -> [wgpu::BindGroupLayout; 3] {
    let texture = |binding, sample_type, view_dimension| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension,
            multisampled: false,
        },
        count: None,
    };
    let uniform = |binding, dynamic| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: crate::render::UNIFORM_STAGES,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: wgpu::BufferSize::new(if dynamic { size_of::<TileUniforms>() as u64 } else { 0 }),
        },
        count: None,
    };
    let filterable = wgpu::TextureSampleType::Float { filterable: true };
    let layer_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("3d tiles"),
        entries: &[
            uniform(0, true),
            uniform(1, false),
            texture(2, filterable, wgpu::TextureViewDimension::D2Array),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let tile_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("3d tiles tile"),
        entries: &[
            // The features' colors, read by the vertex shader too (a feature hidden)
            wgpu::BindGroupLayoutEntry {
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ..texture(
                    1,
                    wgpu::TextureSampleType::Float { filterable: false },
                    wgpu::TextureViewDimension::D2,
                )
            },
            texture(2, wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2),
        ],
    });
    let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("3d tiles image"),
        entries: &[texture(1, filterable, wgpu::TextureViewDimension::D2)],
    });

    [layer_layout, tile_layout, image_layout]
}

/// A texture of one RGBA8 texel
fn texel(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, rgba: [u8; 4]) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d::default(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    queue.write_texture(
        texture.as_image_copy(),
        &rgba,
        wgpu::TexelCopyBufferLayout::default(),
        wgpu::Extent3d::default(),
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}
