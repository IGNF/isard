//! The sun's shadows and the night on wgpu: the renderer's (`isard_graphic_engine::renderer::shadows`: the
//! darkening pass's uniforms and draw) and the sun's view (`isard_map::camera::sunlight`), drawn here with the targets they read: the sun's map and the camera's depth (both depth
//! buffers with their depth packed in a color, `SceneDepth`); the darkening pass is drawn from its list by `render::draw`
//! through the renderer's `encode`.

use super::Engine;
use crate::render::shared::view::{self, ViewGroup};
use isard_graphic_engine::renderer::shadows::{Shadows, Sun};
use isard_map::camera::View;
use isard_map::camera::sunlight;
use isard_rhi::memory::{Gpu, Image, Object, TargetFormat};
use isard_rhi::wgpu::memory::Memory;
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
    /// (`isard_graphic_engine::renderer::frame::Targets`: the camera's depth, the sun's map)
    own: Option<(Image, Image)>,
}

impl SceneDepth {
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
        let mut made = Self::of(memory, (&image, &depth_image));

        made.own = Some((image, depth_image));

        made
    }

    /// Its color's image when its own (a probe's), as the GPU's memory reads it back (`Gpu::read`)
    pub(super) fn own_image(&self) -> Option<&Image> {
        self.own.as_ref().map(|(color, _)| color)
    }

    /// The views on targets the frame graph keeps (`isard_graphic_engine::renderer::frame::Targets`)
    pub(super) fn of(memory: &Memory, (image, depth_image): (&Image, &Image)) -> Self {
        let objects = memory.objects();
        let (Some(color), Some(depth)) = (objects.attachment(image), objects.attachment(depth_image)) else {
            unreachable!("targets alive")
        };

        Self {
            depth,
            color,
            image: image.object(),
            own: None,
        }
    }
}

/// The scene's shadows, the sun's map, the darkening pass (reading the camera's depth: the engine's `scene_depth`)
pub(super) struct Scene {
    shadows: Shadows,
    /// The view of the sun, as the layers read it (group 0)
    sun_view: ViewGroup,
}

impl Scene {
    fn new(engine: &Engine, sun: Sun) -> Self {
        let shared = &engine.shared;

        Self {
            shadows: Shadows::new(&shared.memory, sun),
            sun_view: engine.view_binding.separate_group(&shared.memory),
        }
    }

    /// How dark the night is, 0 to 1
    pub(super) fn night(&self) -> f32 {
        self.shadows.night()
    }

    /// The view of the sun over the ground around `view`'s center (from straight above without its shadows)
    pub(super) fn sun_camera(&self, view: &View) -> View {
        sunlight::sun_view(view, &self.shadows.sun)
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
        view::write_as(queue, &self.sun_view.buffer, sun, (0, true), clip);
        self.shadows
            .prepare(memory, &sunlight::shadow_frame(view, sun, size, flat), (camera, map));
    }

    /// The sun's view, as the layers read it (group 0) in the sun's map
    pub(super) fn sun_view(&self) -> &ViewGroup {
        &self.sun_view
    }

    /// Its shadows, as the frame graph walks them (`isard_graphic_engine::renderer::frame::Scene::shadows`)
    pub(super) fn shadows(&self) -> &Shadows {
        &self.shadows
    }
}

#[wasm_bindgen]
impl Engine {
    /// The sun casting shadows and the night: its azimuth (degrees clockwise from north) and altitude (degrees above
    /// the horizon), the shadows' opacity (0 to 1; none under the horizon or not a number), how dark the night is (0 to
    /// 1: the frame tinted, the lights of the layers on). Neither shadows nor night: nothing drawn
    #[wasm_bindgen(js_name = setSun)]
    pub fn set_sun(&mut self, azimuth: f64, altitude: f64, opacity: f32, night: f32) {
        match (sunlight::sunlight(azimuth, altitude, opacity, night), &mut self.scene) {
            (None, _) => self.scene = None,
            (Some(sun), Some(scene)) => scene.shadows.sun = sun,
            (Some(sun), None) => self.scene = Some(Scene::new(self, sun)),
        }
        (self.redraw)();
    }
}
