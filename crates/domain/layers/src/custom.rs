//! A layer an application draws with its own WGSL (the web's `addShaderLayer`, as any host's): placed at an anchor, its
//! vertices in metres east, north and up there. What it draws and its data on the GPU are the renderer's
//! (`isard_graphic_engine::renderer::custom::draws`).

#[cfg(isard_api)]
pub mod api;

use crate::Frame;
use crate::relief::kept::KeptAltitudes;
use glam::DVec3;
use isard_graphic_engine::renderer::custom::CustomMaterial;
use isard_graphic_engine::renderer::custom::draws::CustomDraws;
use isard_graphic_engine::renderer::draw::{DrawList, Resources};
use isard_map::map::layer::Layer;
use isard_map::map::update::FrameLoading;
use isard_rhi::memory::Gpu;
use std::any::Any;

/// A custom layer: what it draws, and where it stands
pub struct CustomLayer {
    /// What it draws: its attributes, indices, textures and uniforms set there
    pub draws: CustomDraws,
    /// Longitude, latitude (degrees), altitude (metres above the ellipsoid)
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
    type Altitudes = KeptAltitudes;

    // Its uniforms written and its draw listed: it asks for no other frame
    fn update(&mut self, frame: &Frame<'_>, _loading: &FrameLoading<'_>) -> bool {
        self.draws.prepare(frame, &frame.view.enu_matrix(self.anchor));

        false
    }

    fn list(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some((self.draws.list(), &self.draws))
    }

    fn solid(&self) -> bool {
        self.draws.solid()
    }

    // Its frame is at the anchor's copy of the world nearest the view's center
    fn repeats(&self) -> bool {
        false
    }

    fn scene_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn Any> {
        Some(self)
    }

    fn pickable(&self) -> bool {
        self.draws.pickable()
    }
}
