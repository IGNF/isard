//! The network layer on wgpu: its page API (`bindings`) and its part of the frame. The layer itself, without a GPU, is
//! the scene's (`isard_scene::networks::network`), drawn from its list by `render::draw` (`Material::Network`, its
//! pipelines made from its description: `Pipelines`); on flat ground, where half floats can be drawn into, its halo is
//! drawn here as a heat map laid under the lines (`heat`).

mod bindings;
mod heat;

use crate::layer::{Encode, Frame, FramePass, Layer, PassTimes};
use crate::render::Shared;
use crate::render::draw::groups;
use crate::render::draw::steps::{self, Steps};
use crate::render::shaders::{self, Shader};
use crate::render::shared::table;
use isard_core::draw::{Bindings, DrawList, Material, Pass};
use isard_core::networks::NetworkStyle;
use isard_core::style::stops;
pub use isard_scene::networks::network::NetworkLayer as SceneNetwork;
use isard_scene::networks::network::{Halo, NetworkUniforms};
use std::rc::Rc;

/// The network's materials: its lines, its halo drawn directly
const MATERIALS: [Material; 2] = [Material::Network { halo: false }, Material::Network { halo: true }];

/// The pipelines of the network layers, made with the first: the lines and the halo drawn directly (from their
/// description), the heat map's lines, blur and laying
pub struct Pipelines {
    /// Group 2: a pass's slot of uniforms, the values, the edges' nodes, costs and scales, the ramp
    pub layout: wgpu::BindGroupLayout,
    pub(crate) steps: Steps,
    heat_lines: wgpu::RenderPipeline,
    heat: heat::Pipelines,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = group_layout(device);
        let pipeline_layout = |label| shared.pipeline_layout(device, label, &[&shared.overlay_layout, &layout]);
        let module = shaders::module(device, &Shader::Network);
        let pieces = MATERIALS[0].vertices().buffers[0];
        let attributes = steps::attributes(&pieces);
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        // Off the frame, into the heat map
        let heat_lines = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("network, heat lines"),
            layout: Some(&pipeline_layout("network, heat lines")),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(steps::buffer(&pieces, &attributes))],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment_heat"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: heat::HEAT_FORMAT,
                    blend: Some(wgpu::BlendState { color: add, alpha: add }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: steps::primitive(&MATERIALS[0].vertices()),
            depth_stencil: None,
            multisample: crate::render::multisample(1),
            multiview_mask: None,
            cache: None,
        });

        Self {
            steps: Steps::new(device, shared, pipeline_layout("network"), ("network", &MATERIALS)),
            heat_lines,
            heat: heat::Pipelines::new(device, shared),
            layout,
        }
    }

    /// The pipelines of the engine's network layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .materials
            .network
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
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

/// The scene's network layer (which it derefs to) and its halo's heat map
pub struct NetworkLayer {
    scene: SceneNetwork,
    pipelines: Rc<Pipelines>,
    heat: heat::Heat,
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
        let pipelines = Pipelines::of(&engine.gpu.device, &engine.shared);

        Ok(Self {
            scene: SceneNetwork::new(&engine.shared.memory, mercator, edges, lines, costs, style)?,
            pipelines,
            heat: heat::Heat::new(&engine.gpu.device),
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
        let heat = frame.shared.float_targets.then(heat::line_width);

        self.scene.prepare(&frame.scene(), heat);
        if self.scene.halo() == Halo::Heat {
            let ratio = frame.pixel_ratio;
            let style = &self.scene.style;
            let canvas = (
                (frame.camera.width * ratio).round() as u32,
                (frame.camera.height * ratio).round() as u32,
            );

            self.heat.prepare(
                (frame.device, frame.queue, frame.shared),
                &self.pipelines.heat,
                canvas,
                (
                    stops(&style.halo, frame.camera.zoom) * ratio * 0.5 + 1.0,
                    f64::from(style.halo_opacity),
                ),
            );
        }

        false
    }

    fn draws(&self) -> Option<(&DrawList, &dyn crate::render::draw::Resources)> {
        Some((self.scene.list(), &self.scene))
    }

    fn offscreen(&self, encoder: &mut wgpu::CommandEncoder, encode: &Encode, times: &mut PassTimes<'_, '_>) {
        if self.scene.halo() != Halo::Heat {
            return;
        }

        let (pieces, spans, bindings) = self.scene.heat_draws();
        let Bindings::Network { overlay, network } = bindings else {
            return;
        };
        let Some(group) = groups::network(encode.shared, &network) else {
            return;
        };

        if let Some(mut pass) = self.heat.lines_pass(encoder, times) {
            let objects = encode.shared.memory.objects();
            let pieces = objects.buffer(pieces);
            let stride = u64::from(MATERIALS[0].vertices().buffers[0].stride);

            pass.set_pipeline(&self.pipelines.heat_lines);
            pass.set_bind_group(0, encode.view_group, &[]);
            pass.set_bind_group(1, &groups::overlay(encode.shared, &overlay), &[]);
            pass.set_bind_group(2, &group, network.offset.as_slice());
            // Each range from its own first piece (no first instance on WebGL2)
            for span in spans {
                pass.set_vertex_buffer(
                    0,
                    pieces.slice(u64::from(span.first) * stride..u64::from(span.end) * stride),
                );
                pass.draw(span.vertices.0..span.vertices.1, 0..span.end - span.first);
            }
        }
        self.heat.blur(encoder, &self.pipelines.heat, times);
    }

    /// The heat map laid under its lines, or its halo drawn directly before them (its list)
    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        let pass = frame.render();

        if self.scene.halo() == Halo::Heat {
            self.heat.lay(pass, &self.pipelines.heat);
        }
        crate::render::draw::encode(pass, (self.scene.list(), &self.scene), Pass::Color, encode);
    }
}
