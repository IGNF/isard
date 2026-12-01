//! Points on the GPU: the vertices of `lidar::points` (position around an anchor, color and class, intensity,
//! returns; `STRIDE` bytes each) drawn as quads, an instance each (`points.wgsl`), listed by the scene
//! (`isard_scene::lidar::points`: their look, a slot of uniforms a node, the palette and the ramp; with Eye-Dome
//! Lighting their targets and the EDL laid over the frame, `edl.wgsl`) and drawn by `render::draw` from the core's
//! description of their materials (`Material::Points`, `Material::Edl`): here their groups' layouts and pipelines.
//!
//! - `copc`: the COPC layer (its octree, its requests, its nodes on the GPU)

pub mod copc;

use crate::render::Shared;
use crate::render::draw::steps::Steps;
use isard_graphic_engine::renderer::draw::Material;
use isard_rhi::memory::Buffer;
use std::rc::Rc;
use std::sync::LazyLock;

/// A node's points on the GPU: their vertices (`STRIDE` bytes each, an instance each, in the GPU's memory)
pub struct GpuPoints {
    pub buffer: Buffer,
    pub count: u32,
}

/// The points' materials: in the frame, lit into the layer's targets
static MATERIALS: LazyLock<Vec<Material>> =
    LazyLock::new(|| vec![Material::Points { lit: false }, Material::Points { lit: true }]);
/// The EDL laid over the frame
static EDL: LazyLock<Vec<Material>> = LazyLock::new(|| vec![Material::Edl]);

/// The pipelines of the engine's point clouds, made with the first: their materials' (into the frame, the layer's
/// targets, the picking pass; the EDL over the frame) and their groups' layouts
pub struct Pipelines {
    /// Group 1 of the points: a node's uniforms (a dynamic offset), the look's, the palette, the ramp, the sampler
    pub layout: wgpu::BindGroupLayout,
    /// The ramp's sampler (linear)
    pub sampler: wgpu::Sampler,
    /// The EDL's group (0): its uniforms, the points' color and depth packed
    pub edl_layout: wgpu::BindGroupLayout,
    /// `Material::Points`, from its description
    pub(crate) steps: Steps,
    /// `Material::Edl`, from its description
    pub(crate) edl: Steps,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let (layout, edl_layout) = group_layouts(device);
        let points_layout = shared.pipeline_layout(device, "points", &[&layout]);
        // Over the screen, no view: its group at 0
        let edl_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("edl"),
            bind_group_layouts: &[Some(&edl_layout)],
            immediate_size: 0,
        });

        Self {
            steps: Steps::new(device, shared, points_layout, ("points", &MATERIALS)),
            edl: Steps::new(device, shared, edl_pipeline_layout, ("edl", &EDL)),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("points"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            layout,
            edl_layout,
        }
    }

    /// The pipelines of the engine's point clouds, made with the first
    pub fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .materials
            .points
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// The layouts of the points' group (1: a node's uniforms with a dynamic offset, the look's, the palette, the ramp, the
/// sampler) and of the EDL's (0: its uniforms, the points' color and depth)
fn group_layouts(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::BindGroupLayout) {
    let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    };
    let uniform = |dynamic| wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: dynamic,
        min_binding_size: None,
    };
    let texture = |sample_type| wgpu::BindingType::Texture {
        sample_type,
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("points"),
        entries: &[
            entry(0, both, uniform(true)),
            entry(1, both, uniform(false)),
            entry(2, both, texture(wgpu::TextureSampleType::Float { filterable: false })),
            entry(3, both, texture(wgpu::TextureSampleType::Float { filterable: true })),
            entry(4, both, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
        ],
    });
    let fragment = wgpu::ShaderStages::FRAGMENT;
    let edl_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("edl"),
        entries: &[
            entry(0, fragment, uniform(false)),
            entry(
                1,
                fragment,
                texture(wgpu::TextureSampleType::Float { filterable: false }),
            ),
            entry(
                2,
                fragment,
                texture(wgpu::TextureSampleType::Float { filterable: false }),
            ),
        ],
    });

    (layout, edl_layout)
}
