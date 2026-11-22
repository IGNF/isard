//! The network layer on wgpu: its page API (`bindings`) and its part of the frame. The layer itself, without a GPU, is
//! the scene's (`isard_scene::networks::network`), drawn from its list by `render::draw` (`Material::Network`, its
//! pipelines made from its description: `Pipelines`); on flat ground, where half floats can be drawn into, its halo as
//! a heat map laid under the lines, drawn off the frame from the scene's stages (`Material::NetworkHeat`,
//! `Material::HeatBlur`, `Material::HeatLay`).

mod bindings;

use crate::layer::{Frame, Layer};
use crate::render::Shared;
use crate::render::draw::steps::Steps;
use crate::render::shared::table;
use isard_core::draw::{DrawList, Material, Pass};
use isard_core::networks::NetworkStyle;
pub use isard_scene::networks::network::NetworkLayer as SceneNetwork;
use isard_scene::networks::network::NetworkUniforms;
use std::rc::Rc;

/// The network's materials: its lines, its halo drawn directly, the heat map's lines
const MATERIALS: [Material; 3] = [
    Material::Network { halo: false },
    Material::Network { halo: true },
    Material::NetworkHeat,
];
/// The heat map blurred and laid: over the screen, their own group at 0
const HEAT: [Material; 2] = [Material::HeatBlur, Material::HeatLay];

/// The pipelines of the network layers, made with the first, from their description: the lines, the halo drawn
/// directly, the heat map's lines (`steps`), its blur and laying (`heat`)
pub struct Pipelines {
    /// Group 2: a pass's slot of uniforms, the values, the edges' nodes, costs and scales, the ramp
    pub layout: wgpu::BindGroupLayout,
    pub(crate) steps: Steps,
    /// Group 0 of the heat map's passes over the screen: a pass's slot of uniforms, the sampler, the source map
    pub heat_layout: wgpu::BindGroupLayout,
    pub(crate) heat: Steps,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = group_layout(device);
        let heat_layout = heat_layout(device);
        // Over the screen, no view: its group at 0
        let heat_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("network heat"),
            bind_group_layouts: &[Some(&heat_layout)],
            immediate_size: 0,
        });

        Self {
            steps: Steps::new(
                device,
                shared,
                shared.pipeline_layout(device, "network", &[&shared.overlay_layout, &layout]),
                ("network", &MATERIALS),
            ),
            heat: Steps::new(device, shared, heat_pipeline_layout, ("network heat", &HEAT)),
            layout,
            heat_layout,
        }
    }

    /// Makes the pipelines of the engine's network layers with the first (`Materials::network`, which the frame's draws
    /// read)
    fn make(device: &wgpu::Device, shared: &Shared) {
        shared
            .materials
            .network
            .get_or_init(|| Rc::new(Self::new(device, shared)));
    }
}

/// The layout of a network's group (2): a pass's slot of uniforms (its offset given per draw), the values, the edges'
/// nodes, costs and scales, the ramp and its sampler
fn group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("network"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(size_of::<NetworkUniforms>() as u64),
                },
                count: None,
            },
            table::layout_entry(1),
            texture(2, wgpu::TextureSampleType::Uint),
            table::layout_entry(3),
            table::layout_entry(4),
            texture(5, wgpu::TextureSampleType::Float { filterable: true }),
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// The layout of the heat map's group (0) over the screen: a pass's slot of uniforms (its offset given per draw), the
/// sampler, the source map
fn heat_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("network heat"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// The scene's network layer (which it derefs to)
pub struct NetworkLayer {
    scene: SceneNetwork,
}

impl std::ops::Deref for NetworkLayer {
    type Target = SceneNetwork;

    fn deref(&self) -> &SceneNetwork {
        &self.scene
    }
}

impl std::ops::DerefMut for NetworkLayer {
    fn deref_mut(&mut self) -> &mut SceneNetwork {
        &mut self.scene
    }
}

impl NetworkLayer {
    /// The network's layer (`SceneNetwork::new`'s arguments), its pipelines made with the first
    fn new(
        engine: &crate::engine::Engine,
        (mercator, edges): (&[f64], &[u32]),
        lines: Option<(&[u32], &[f64])>,
        costs: Option<&[f32]>,
        style: NetworkStyle,
    ) -> Result<Self, String> {
        Pipelines::make(&engine.gpu.device, &engine.shared);

        Ok(Self {
            scene: SceneNetwork::new(&engine.shared.memory, mercator, edges, lines, costs, style)?,
        })
    }
}

impl isard_engine::layer::LayerState for NetworkLayer {
    fn repeats(&self) -> bool {
        false
    }

    fn pickable(&self) -> bool {
        self.scene.list().passes.has(Pass::Pick)
    }
}

impl Layer for NetworkLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        // The halo as a heat map where half floats can be drawn into
        let heat = frame
            .shared
            .float_targets
            .then(isard_scene::networks::network::heat_line_width);

        self.scene.prepare(&frame.scene(), heat);

        false
    }

    fn draws(&self) -> Option<(&DrawList, &dyn crate::render::draw::Resources)> {
        Some((self.scene.list(), &self.scene))
    }

    /// Its list in the frame graph, the heat map laid among its draws
    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_core::draw::Resources)> {
        Some((self.scene.list(), &self.scene))
    }

    /// Its heat map's lines and blur, off the frame before
    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_core::draw::Resources)> {
        self.scene
            .stages()
            .into_iter()
            .map(|list| (list, &self.scene as &dyn isard_core::draw::Resources))
            .collect()
    }
}
