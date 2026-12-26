//! The sun's shadows and the night on wgpu: the renderer's (`isard_graphic_engine::renderer::shadows`: the
//! darkening pass's uniforms and draw) and the sun's view (`isard_map::camera::sunlight`), drawn here with the targets they read: the sun's map and the camera's depth (both depth
//! buffers with their depth packed in a color, `SceneDepth`); the darkening pass is drawn from its list by the renderer
//! through the renderer's `encode`.

use super::Engine;
use isard_graphic_engine::renderer::shadows::{Shadows, Sun};
use isard_map::camera::View;
use isard_map::camera::sunlight;
use isard_rhi::memory::{Image, Object};
use isard_rhi::wgpu::memory::Memory;
use wasm_bindgen::prelude::*;

/// A scene's depth as its readers bind it: its depth in a color (`render::SCENE_DEPTH_FORMAT`), which the camera's is
/// read from (by the darkening pass, and by the labels hidden behind the buildings: `Layer::wants_scene_depth`); a
/// target of the GPU's memory (`Gpu::target`), drawn by the renderer
pub(super) struct SceneDepth {
    /// Its color, as a layer of the page binds it
    #[cfg_attr(
        not(target_arch = "wasm32"),
        expect(dead_code, reason = "read on the web only: by the layers the page draws itself")
    )]
    pub(super) color: wgpu::TextureView,
    /// Its color in the memory, as the groups bind it
    pub(super) image: Object,
}

impl SceneDepth {
    /// The view on the color of a target the frame graph keeps (`isard_graphic_engine::renderer::frame::Targets`)
    pub(super) fn of(memory: &Memory, (image, _depth): (&Image, &Image)) -> Self {
        let Some(color) = memory.objects().attachment(image) else {
            unreachable!("targets alive")
        };

        Self {
            color,
            image: image.object(),
        }
    }
}

/// The scene's shadows, the sun's map, the darkening pass (reading the camera's depth: the engine's `scene_depth`)
pub(super) struct Scene {
    shadows: Shadows,
}

impl Scene {
    fn new(engine: &Engine, sun: Sun) -> Self {
        let shared = &engine.shared;

        Self {
            shadows: Shadows::new(&*shared.memory, sun),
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

    /// Writes the frame's uniforms, reading the camera's depth (`camera`) and the sun's map's (`map`), kept by the
    /// memory, over the canvas's `size`; `flat`: the ground the plane z = 0 where nothing was drawn
    pub(super) fn prepare(
        &mut self,
        memory: &Memory,
        (view, sun): (&View, &View),
        (camera, map, size): (Object, Object, (u32, u32)),
        flat: bool,
    ) {
        self.shadows
            .prepare(memory, &sunlight::shadow_frame(view, sun, size, flat), (camera, map));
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
