//! The sun's shadows and the night. The solid scene (the relief, buildings, trees and models, 3D Tiles: `Layer::
//! encode_depth`) is drawn from the sun into a depth map, an orthographic view along its rays over the ground around the
//! view's center, then from the camera into a depth of its own, both before the frame's pass. In the frame's pass, once
//! the layers under the labels are drawn, a pass over the screen puts each pixel back in the local frame from that
//! depth (the plane z = 0 where nothing was drawn, without relief) and darkens it where the sun's map holds something
//! nearer the sun: multiplied into the frame, the colors and the shading under the shadows stay (`scene.wgsl`).
//!
//! At night (the sun under the horizon, or as the page says) the same pass tints the whole frame, the sky included,
//! in the blue of the night, the shadows fading with the sun's light; then each layer adds its lights to it
//! (`Layer::encode_lights`), which the tint does not darken. Without the sun, its map is drawn from straight above: the
//! heights of what stands around each pixel, whose share of the sky lights it, the streets between the buildings
//! darker than their roofs. The labels are drawn over all of it (`Layer::above_shadows`).

use super::Engine;
use crate::render::view;
use geo::view::camera::View;
use geo::view::sun::{sun_light, sun_view, toward_sun};
use glam::DVec3;
use wasm_bindgen::prelude::*;

/// Pixels of a side of the sun's depth map
const MAP: u32 = 2048;
/// Radius of the ground the sun's map covers around the view's center, in distances from the camera to the center
const REACH: f64 = 1.6;
/// How far around a pixel the night looks for the sky the buildings hide (metres): a street's width or two
const SKY_METRES: f64 = 25.0;

/// The sun the page set: toward it in the local frame (x east, y south, z up) if it casts shadows, their opacity, how
/// dark the night is (0 to 1), the colors of its light and of the sky's in the shadows
#[derive(Clone, Copy, Debug)]
struct Sun {
    toward: Option<DVec3>,
    opacity: f32,
    night: f32,
    light: [[f32; 3]; 2],
}

/// The darkening pass's uniforms (`scene.wgsl`'s `Shade`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ShadeUniforms {
    inverse: [f32; 16],
    light: [f32; 16],
    sun: [f32; 4],
    eye: [f32; 4],
    area: [f32; 4],
    params: [f32; 4],
    sun_light: [f32; 4],
    sky_light: [f32; 4],
    size: [f32; 4],
}

/// A scene's depth: its depth buffer, and its depth in a color (`render::SCENE_DEPTH_FORMAT`), which the camera's is
/// read from (by the darkening pass, and by the labels hidden behind the buildings: `Layer::wants_scene_depth`)
pub(super) struct SceneDepth {
    depth: wgpu::TextureView,
    pub(super) color: wgpu::TextureView,
    size: (u32, u32),
}

impl SceneDepth {
    /// The camera's at the canvas's `size`: `depth` kept if it is that size already
    pub(super) fn camera(device: &wgpu::Device, depth: Option<Self>, size: (u32, u32)) -> Self {
        depth
            .filter(|d| d.size == size)
            .unwrap_or_else(|| Self::new(device, "camera depth", size).0)
    }

    /// A pass drawing the solid scene's depth into it (`keep`: its color kept after the pass, the camera's)
    pub(super) fn pass<'a>(
        &self,
        encoder: &'a mut wgpu::CommandEncoder,
        keep: bool,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) -> wgpu::RenderPass<'a> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene depth"),
            // Alpha 0 where nothing is drawn
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.color,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: if keep {
                        wgpu::StoreOp::Store
                    } else {
                        wgpu::StoreOp::Discard
                    },
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0),
                    store: wgpu::StoreOp::Discard,
                }),
            }),
            timestamp_writes,
            ..Default::default()
        })
    }

    /// At `size`; with the depth buffer's depth to read
    fn new(device: &wgpu::Device, label: &str, size: (u32, u32)) -> (Self, wgpu::TextureView) {
        let (depth, read) = depth_texture(device, label, size);
        let color = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::render::SCENE_DEPTH_FORMAT,
                // A probe's block copied out (`engine::surface`)
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        (Self { depth, color, size }, read)
    }

    /// A probe's, `side` pixels square
    pub(super) fn probe(device: &wgpu::Device, side: u32) -> Self {
        Self::new(device, "surface probe", (side, side)).0
    }
}

/// The sun, its depth map, the darkening pass (reading the camera's depth: the engine's `scene_depth`)
pub(super) struct Scene {
    sun: Sun,
    /// The sun's map, and its depth to read (compared)
    map: (SceneDepth, wgpu::TextureView),
    /// The camera's depth the darkening pass's group binds
    camera: Option<wgpu::TextureView>,
    /// The view of the sun, as the layers read it (group 0)
    sun_view: (wgpu::Buffer, wgpu::BindGroup),
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    group: Option<wgpu::BindGroup>,
    samplers: (wgpu::Sampler, wgpu::Sampler),
}

/// A depth texture at `size` (the frame's format: the 3D Tiles' stand-ins use its stencil): to draw into, and its
/// depth to read
fn depth_texture(device: &wgpu::Device, label: &str, size: (u32, u32)) -> (wgpu::TextureView, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: crate::gpu::DEPTH,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let read = texture.create_view(&wgpu::TextureViewDescriptor {
        aspect: wgpu::TextureAspect::DepthOnly,
        ..Default::default()
    });

    (texture.create_view(&wgpu::TextureViewDescriptor::default()), read)
}

/// The layout of the darkening pass's group: its uniforms, the camera's depth and its sampler, the sun's map and its
/// comparison sampler
fn shade_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let depth = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let sampler = |binding, kind| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(kind),
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("shade"),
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
            sampler(2, wgpu::SamplerBindingType::NonFiltering),
            depth(3),
            sampler(4, wgpu::SamplerBindingType::Comparison),
        ],
    })
}

impl Scene {
    fn new(engine: &Engine, sun: Sun) -> Self {
        let device = &engine.gpu.device;
        let layout = shade_layout(device);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shade"),
            source: wgpu::ShaderSource::Wgsl(
                format!("const MAP: f32 = {MAP}.0;\n{}", include_str!("scene.wgsl")).into(),
            ),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shade"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // Multiplied into the frame, its alpha kept
        let multiply = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Dst,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shade"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: engine.gpu.config.format,
                    blend: Some(multiply),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(crate::render::no_depth()),
            multisample: crate::render::multisample(engine.gpu.samples),
            multiview_mask: None,
            cache: None,
        });

        Self {
            sun,
            map: SceneDepth::new(device, "sun map", (MAP, MAP)),
            camera: None,
            sun_view: engine.view_binding.pick_group(device),
            pipeline,
            layout,
            uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("shade"),
                size: size_of::<ShadeUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            group: None,
            samplers: (
                device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("scene depth"),
                    ..Default::default()
                }),
                device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("sun map"),
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    compare: Some(wgpu::CompareFunction::LessEqual),
                    ..Default::default()
                }),
            ),
        }
    }

    /// How dark the night is, 0 to 1
    pub(super) fn night(&self) -> f32 {
        self.sun.night
    }

    /// The view of the sun over the ground around `view`'s center (from straight above without its shadows)
    pub(super) fn sun_view(&self, view: &View) -> View {
        let center = DVec3::new(0.0, 0.0, view.lift);
        // The tallest things around: a tower's 1000 metres
        let height = 1000.0 * view.vertical;

        sun_view(
            view,
            self.sun.toward.unwrap_or(DVec3::Z),
            center,
            view.center_distance * REACH,
            height,
        )
    }

    /// Writes the frame's uniforms (the sun's view into its group too), the camera's depth (`camera`) bound, the
    /// canvas's `size`; `flat`: the ground the plane z = 0 where nothing was drawn
    pub(super) fn prepare(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        (view, sun): (&View, &View),
        (camera, size): (&wgpu::TextureView, (u32, u32)),
        flat: bool,
    ) {
        view::write_as(queue, &self.sun_view.0, sun, (0, true));
        if self.camera.as_ref() != Some(camera) {
            self.camera = Some(camera.clone());
            self.group = None;
        }

        let radius = view.center_distance * REACH;
        let texel = 2.0 * radius / f64::from(MAP) / sun.far.max(1e-9);
        let t = self.sun.toward.unwrap_or(DVec3::Z).normalize();
        let s = self.sun;

        queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&ShadeUniforms {
                inverse: crate::render::matrix(&view.inverse),
                light: crate::render::clip_matrix(&sun.view_proj),
                sun: [
                    t.x as f32,
                    t.y as f32,
                    t.z as f32,
                    if s.toward.is_some() { 1.0 } else { 0.0 },
                ],
                eye: [view.eye.x as f32, view.eye.y as f32, view.eye.z as f32, s.night],
                area: [0.0, 0.0, (2.0 * radius / f64::from(MAP)) as f32, radius as f32],
                params: [
                    texel as f32,
                    s.opacity,
                    if flat { 1.0 } else { 0.0 },
                    (SKY_METRES * view.vertical) as f32,
                ],
                sun_light: [s.light[0][0], s.light[0][1], s.light[0][2], 0.0],
                sky_light: [s.light[1][0], s.light[1][1], s.light[1][2], 0.0],
                size: [size.0 as f32, size.1 as f32, 0.0, 0.0],
            }),
        );
        if self.group.is_none()
            && let Some(camera) = &self.camera
        {
            self.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shade"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(camera),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.samplers.0),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&self.map.1),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.samplers.1),
                    },
                ],
            }));
        }
    }

    /// The group of the sun's view, as the layers read it (group 0) in the sun's map
    pub(super) fn sun_group(&self) -> &wgpu::BindGroup {
        &self.sun_view.1
    }

    /// A pass drawing the solid scene's depth into the sun's map
    pub(super) fn sun_pass<'a>(
        &self,
        encoder: &'a mut wgpu::CommandEncoder,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) -> wgpu::RenderPass<'a> {
        self.map.0.pass(encoder, false, timestamp_writes)
    }

    /// Darkens the frame drawn so far where the sun does not reach, tints it at night
    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(group) = &self.group else {
            return;
        };

        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[wasm_bindgen]
impl Engine {
    /// The sun casting shadows and the night: its azimuth (degrees clockwise from north) and altitude (degrees above
    /// the horizon), the shadows' opacity (0 to 1; none under the horizon or not a number), how dark the night is (0 to
    /// 1: the frame tinted, the lights of the layers on). Neither shadows nor night: nothing drawn
    #[wasm_bindgen(js_name = setSun)]
    pub fn set_sun(&mut self, azimuth: f64, altitude: f64, opacity: f32, night: f32) {
        let shadows = azimuth.is_finite() && altitude.is_finite() && altitude > 0.0 && opacity > 0.0;
        let night = if night.is_finite() { night.clamp(0.0, 1.0) } else { 0.0 };

        if !shadows && night <= 0.0 {
            self.scene = None;
            (self.redraw)();

            return;
        }

        let sun = Sun {
            toward: shadows.then(|| toward_sun(azimuth, altitude.min(90.0))),
            opacity: opacity.min(1.0),
            night,
            light: sun_light(altitude),
        };

        match &mut self.scene {
            Some(scene) => scene.sun = sun,
            None => self.scene = Some(Scene::new(self, sun)),
        }
        (self.redraw)();
    }
}
