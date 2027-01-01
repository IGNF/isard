//! A layer an application draws with its own WGSL (the web's `addShaderLayer`, as any host's): placed at an anchor, its
//! vertices in metres east, north and up there. What it draws and its data on the GPU are the renderer's
//! (`isard_graphic_engine::renderer::custom::draws`).

#[cfg(isard_api)]
pub mod api;

use crate::Frame;
use glam::DVec3;
use isard_graphic_engine::renderer::custom::CustomMaterial;
use isard_graphic_engine::renderer::custom::draws::CustomDraws;
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_map::map::layer::FrameScene;
use isard_map::map::layer::Layer;
use isard_map::map::update::FrameLoading;
use isard_rhi::memory::Gpu;
use std::any::Any;

/// A custom layer: what it draws, and where it stands
pub struct CustomLayer {
    /// What it draws: its attributes, indices, textures and uniforms set there
    pub draws: CustomDraws,
    /// Longitude, latitude (degrees), altitude (metres above the ellipsoid, as the relief is drawn: times its
    /// exaggeration)
    pub anchor: DVec3,
}

impl CustomLayer {
    /// A layer of `material` at `anchor` (longitude, latitude, altitude), nothing to draw yet
    ///
    /// # Errors
    ///
    /// Its material not well described (`custom::intern`)
    pub fn new(gpu: &dyn Gpu, material: CustomMaterial, anchor: DVec3) -> Result<Self, String> {
        Ok(Self {
            draws: CustomDraws::new(gpu, material)?,
            anchor,
        })
    }
}

impl Layer for CustomLayer {
    // Its uniforms written and its draw listed: it asks for no other frame
    fn update(&mut self, frame: &Frame<'_>, _loading: &FrameLoading<'_>) -> bool {
        self.draws.prepare(frame, &frame.view.enu_matrix(self.anchor));

        false
    }

    /// Its list of the frame (`update`'s), its handles its own
    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        scene.layers.push(Listed {
            list: self.draws.list(),
            resources: &self.draws,
            layering,
        });
    }

    fn solid(&self, _zoom: f64) -> bool {
        self.draws.solid()
    }

    // Its frame is at the anchor's copy of the world nearest the view's center
    fn repeats_on_world_copies(&self) -> bool {
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }

    fn pickable(&self) -> bool {
        self.draws.pickable()
    }
}
