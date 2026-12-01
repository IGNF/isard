//! An extrusion layer's blocks (`Material::Blocks` of `Blocks::Batches`, `extrusions.wgsl`): the layout of a batch's
//! group, and their pipelines in each pass, solid or translucent (`steps`). A vector style's blocks are among the
//! vector tiles' materials (`vectors::Pipelines` making them)

use crate::render::Shared;
use crate::render::draw::steps::Steps;
use isard_graphic_engine::renderer::draw::{Blocks, Material};
use isard_rhi::wgpu::table;
use std::rc::Rc;

/// The materials of an extrusion layer: its blocks, solid and translucent
const MATERIALS: [Material; 2] = [
    Material::Blocks {
        translucent: false,
        source: Blocks::Batches,
    },
    Material::Blocks {
        translucent: true,
        source: Blocks::Batches,
    },
];

/// An extrusion layer's blocks' pipelines, made with the first layer drawing them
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
        let steps = Steps::new(device, shared, pipeline_layout, ("extrusions", &MATERIALS));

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
