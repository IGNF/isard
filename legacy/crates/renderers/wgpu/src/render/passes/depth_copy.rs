//! The camera's depth copied small (`Material::DepthCopy`, `isard_scene::depth_copy`): its pipeline, from the
//! material's description, and its group's layout (0: the step, the camera's depth packed in a color)

use crate::render::Shared;
use crate::render::draw::steps::Steps;
use isard_graphic_engine::renderer::draw::Material;
use std::rc::Rc;

const MATERIALS: [Material; 1] = [Material::DepthCopy];

/// The copy's pipeline and its group's layout, made with the first copy
pub struct Pipelines {
    /// Its group (0): the step's uniforms, the camera's depth
    pub layout: wgpu::BindGroupLayout,
    pub(crate) steps: Steps,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("depth copy"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        // Over the screen, no view: its group at 0
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("depth copy"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });

        Self {
            steps: Steps::new(device, shared, pipeline_layout, ("depth copy", &MATERIALS)),
            layout,
        }
    }

    /// The copy's pipeline, made with the first copy
    pub fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .materials
            .depth_copy
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}
