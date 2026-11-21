//! The sun's shadows and the night on wgpu: the scene's (`isard_scene::shadows`: the sun, its view, the darkening
//! pass's uniforms and draw), drawn here with the targets they read: the sun's map and the camera's depth (both depth
//! buffers with their depth packed in a color, `SceneDepth`), the pass's pipeline made from its material's description
//! (`Material::Shade`), its group from its own (`groups::shade`).

use super::Engine;
use super::analysis::viewshed::{texture_entry, uniform_entry};
use crate::render::Shared;
use crate::render::draw::groups;
use crate::render::draw::memory::Memory;
use crate::render::draw::steps::Steps;
use crate::render::shared::view;
use isard_core::draw::gpu::{Gpu, Image, Object, TargetFormat};
use isard_core::draw::{Bindings, Material, Pass, Resources};
use isard_core::view::camera::View;
use isard_scene::shadows::{Shadows, Sun};
use wasm_bindgen::prelude::*;

/// A scene's depth: its depth buffer, and its depth in a color (`render::SCENE_DEPTH_FORMAT`), which the camera's is
/// read from (by the darkening pass, and by the labels hidden behind the buildings: `Layer::wants_scene_depth`); both
/// targets of the GPU's memory (`Gpu::target`), as the described groups bind them
pub(super) struct SceneDepth {
    /// Its depth buffer and its color, as a pass draws into them
    depth: wgpu::TextureView,
    pub(super) color: wgpu::TextureView,
    /// Its color in the memory, as the groups bind it
    pub(super) image: Object,
    /// Its images when its own (a probe's, the relief's ground); none when the frame graph's targets
    /// (`isard_scene::graph::Targets`: the camera's depth, the sun's map)
    _own: Option<(Image, Image)>,
    size: (u32, u32),
}

impl SceneDepth {
    /// The camera's at the canvas's `size`: `depth` kept if it is that size already
    pub(super) fn camera(memory: &Memory, depth: Option<Self>, size: (u32, u32)) -> Self {
        depth
            .filter(|d| d.size == size)
            .unwrap_or_else(|| Self::new(memory, size))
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

    /// At `size`, its two targets made by `memory`
    pub(super) fn new(memory: &Memory, size: (u32, u32)) -> Self {
        let target = |format| {
            memory
                .target(format, size)
                .unwrap_or_else(|e| unreachable!("a scene's depth within the device's textures: {e}"))
        };
        let (image, depth_image) = (target(TargetFormat::Packed), target(TargetFormat::Depth));
        let mut made = Self::of(memory, (&image, &depth_image), size);

        made._own = Some((image, depth_image));

        made
    }

    /// The views on targets the frame graph keeps (`isard_scene::graph::Targets`), `size` large
    pub(super) fn of(memory: &Memory, (image, depth_image): (&Image, &Image), size: (u32, u32)) -> Self {
        let objects = memory.objects();
        let (Some(color), Some(depth)) = (objects.attachment(image), objects.attachment(depth_image)) else {
            unreachable!("targets alive")
        };

        Self {
            depth,
            color,
            image: image.object(),
            _own: None,
            size,
        }
    }
}

/// The scene's shadows, the sun's map, the darkening pass (reading the camera's depth: the engine's `scene_depth`)
pub(super) struct Scene {
    shadows: Shadows,
    /// The view of the sun, as the layers read it (group 0)
    sun_view: (wgpu::Buffer, wgpu::BindGroup),
    /// The pass's pipeline (`Material::Shade`), its group's layout and samplers (the nearest texel, compared)
    steps: Steps,
    layout: wgpu::BindGroupLayout,
    samplers: (wgpu::Sampler, wgpu::Sampler),
}

/// The layout of the darkening pass's group: its uniforms, the camera's depth and its sampler, the sun's map and its
/// comparison sampler
fn shade_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let d2 = wgpu::TextureViewDimension::D2;
    let sampler = |binding, kind| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(kind),
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("shade"),
        entries: &[
            uniform_entry(0, wgpu::ShaderStages::FRAGMENT, false),
            texture_entry(1, wgpu::TextureSampleType::Float { filterable: false }, d2),
            sampler(2, wgpu::SamplerBindingType::NonFiltering),
            texture_entry(3, wgpu::TextureSampleType::Depth, d2),
            sampler(4, wgpu::SamplerBindingType::Comparison),
        ],
    })
}

impl Scene {
    fn new(engine: &Engine, sun: Sun) -> Self {
        let shared = &engine.shared;
        let device = shared.memory.device();
        let layout = shade_layout(device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shade"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });

        Self {
            shadows: Shadows::new(&shared.memory, sun),
            sun_view: engine.view_binding.separate_group(device),
            steps: Steps::new(device, shared, pipeline_layout, ("shade", &[Material::Shade])),
            layout,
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
        self.shadows.night()
    }

    /// The view of the sun over the ground around `view`'s center (from straight above without its shadows)
    pub(super) fn sun_view(&self, view: &View) -> View {
        self.shadows.sun_view(view)
    }

    /// Writes the frame's uniforms (the sun's view into its group too), reading the camera's depth (`camera`) and the
    /// sun's map's (`map`), kept by the memory, over the canvas's `size`; `flat`: the ground the plane z = 0 where
    /// nothing was drawn
    pub(super) fn prepare(
        &mut self,
        (memory, queue): (&Memory, &wgpu::Queue),
        (view, sun, clip): (&View, &View, &view::Clip),
        (camera, map, size): (Object, Object, (u32, u32)),
        flat: bool,
    ) {
        // The sun's view shares the camera's local frame: the box in it cuts the shadows as the layers
        view::write_as(queue, &self.sun_view.0, sun, (0, true), clip);
        self.shadows.prepare(memory, (view, sun), (size, flat), (camera, map));
    }

    /// The group of the sun's view, as the layers read it (group 0) in the sun's map
    pub(super) fn sun_group(&self) -> &wgpu::BindGroup {
        &self.sun_view.1
    }

    /// Its shadows, as the frame graph walks them (`isard_scene::graph::Scene::shadows`)
    pub(super) fn shadows(&self) -> &Shadows {
        &self.shadows
    }

    /// Darkens the frame drawn so far where the sun does not reach, tints it at night (the scene's pass, `prepare`)
    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, shared: &Shared) {
        let list = self.shadows.list();

        for draw in list.runs().flat_map(|(_, draws)| draws) {
            let (Some(pipeline), Some(Bindings::Own { group })) = (
                self.steps.get(draw.material, Pass::Color, false).first(),
                self.shadows.bindings(draw),
            ) else {
                continue;
            };

            pass.set_pipeline(pipeline);
            pass.set_bind_group(
                0,
                &groups::shade(shared, &self.layout, &group, (&self.samplers.0, &self.samplers.1)),
                &[],
            );
            for span in list.spans(draw) {
                pass.draw(span.vertices.0..span.vertices.1, span.first..span.end);
            }
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// The sun casting shadows and the night: its azimuth (degrees clockwise from north) and altitude (degrees above
    /// the horizon), the shadows' opacity (0 to 1; none under the horizon or not a number), how dark the night is (0 to
    /// 1: the frame tinted, the lights of the layers on). Neither shadows nor night: nothing drawn
    #[wasm_bindgen(js_name = setSun)]
    pub fn set_sun(&mut self, azimuth: f64, altitude: f64, opacity: f32, night: f32) {
        match (Sun::new(azimuth, altitude, opacity, night), &mut self.scene) {
            (None, _) => self.scene = None,
            (Some(sun), Some(scene)) => scene.shadows.sun = sun,
            (Some(sun), None) => self.scene = Some(Scene::new(self, sun)),
        }
        (self.redraw)();
    }
}
