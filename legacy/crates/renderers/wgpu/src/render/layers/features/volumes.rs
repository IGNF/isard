//! The volume layer on wgpu: its page API. The layer itself, without a GPU, is the scene's
//! (`isard_scene::city::volumes`), drawn from its list by `render::draw` (`Material::Volumes`, its pipelines made from
//! its description: `Pipelines`).

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::Shared;
use crate::render::draw::steps::Steps;
use isard_engine::layer::SceneLayer;
use isard_graphic_engine::renderer::draw::{DrawList, Material};
use isard_graphic_engine::scene::shapes::Polygons;
use isard_rhi::wgpu::table;
pub use isard_scene::city::volumes::VolumeLayer as SceneVolumes;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// The pipelines of the volume layers, made with the first
pub struct Pipelines {
    /// Group 3: the heights' table (binding 1, no uniforms)
    pub layout: wgpu::BindGroupLayout,
    pub(crate) steps: Steps,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("volumes"),
            entries: &[table::layout_entry(1)],
        });
        let pipeline_layout = shared.pipeline_layout(
            device,
            "volumes",
            &[&shared.overlay_layout, &shared.features_layout, &layout],
        );

        Self {
            steps: Steps::new(device, shared, pipeline_layout, ("volumes", &[Material::Volumes])),
            layout,
        }
    }

    /// The pipelines of the engine's volume layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .materials
            .volumes
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// The scene's volume layer, drawn from its list
pub struct VolumeLayer(SceneVolumes);

impl std::ops::Deref for VolumeLayer {
    type Target = SceneVolumes;

    fn deref(&self) -> &SceneVolumes {
        &self.0
    }
}

impl std::ops::DerefMut for VolumeLayer {
    fn deref_mut(&mut self) -> &mut SceneVolumes {
        &mut self.0
    }
}

isard_engine::delegate_state!(VolumeLayer, 0);

impl Layer for VolumeLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        SceneLayer::prepare(&mut self.0, &frame.scene())
    }

    fn draws(&self) -> Option<(&DrawList, &dyn crate::render::draw::Resources)> {
        Some((SceneLayer::list(&self.0).0, &self.0))
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        Some(SceneLayer::list(&self.0))
    }

    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_graphic_engine::renderer::draw::Resources)> {
        SceneLayer::stages(&self.0)
    }
}

#[wasm_bindgen]
impl Engine {
    // Volume layer of `feature_count` features: polygons given as `addFills` takes them (Mercator [0, 1],
    // interleaved), each between its feature's floor and ceiling (`setVolumeHeights`). Throws (to JavaScript) when the
    // features need a table past the GPU's largest texture. (`//`: the `///` comments are copied into the bindings)
    /// Volume layer
    ///
    /// # Errors
    ///
    /// A table too large
    #[wasm_bindgen(js_name = addVolumes)]
    pub fn add_volumes(
        &mut self,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, crate::host::Error> {
        let points = isard_graphic_engine::scene::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        // The volumes' pipelines made with the first layer drawing them
        Pipelines::of(&self.gpu.device, &self.shared);

        let layer = SceneVolumes::new(&self.shared.memory, &polygons, feature, feature_count)?;

        Ok(self.add_layer(Box::new(VolumeLayer(layer))))
    }

    /// New polygons of a volume layer
    #[wasm_bindgen(js_name = setVolumes)]
    pub fn set_volumes(&mut self, id: u32, points: &[f64], ring_start: &[u32], polygon_start: &[u32], feature: &[u32]) {
        let points = isard_graphic_engine::scene::points(points);
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<VolumeLayer>(id) {
            layer.set_geometry(
                &shared.memory,
                &Polygons {
                    points: &points,
                    ring_start,
                    polygon_start,
                },
                feature,
            );
        }
    }

    // Four numbers a feature: floor and ceiling (metres), then 1 where each is above the sea, 0 above the ground
    /// Floors and ceilings of a volume layer
    #[wasm_bindgen(js_name = setVolumeHeights)]
    pub fn set_volume_heights(&mut self, id: u32, heights: &[f32]) {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<VolumeLayer>(id) {
            layer.set_heights(&shared.memory, heights);
        }
    }
}
