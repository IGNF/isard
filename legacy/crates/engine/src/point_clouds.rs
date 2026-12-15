//! The point cloud layers as the engine's map holds them, whatever draws them: `isard_layers::lidar::layer`'s layer
//! added to the map (`Map::add_point_cloud`, wgpu's and Metal's alike), its host the engine's (`host`: the clock, a
//! frame asked for, the console), its tasks the map's (`Map::point_cloud_tasks`), what its tasks gave taken in at the
//! frame's first step and its nodes uploaded at the frame's upload step, its nodes kept within the map's GPU memory
//! budget (`LayerState`).

use crate::layer::LayerState;
use crate::loading::{LoadingProfile, Memory, Unloadable};
use crate::map::LayerSlots as _;
pub use isard_layers::lidar::layer::{
    FilesSource, Inverse, Loading, OwnFiles, PointCloudCrs, PointCloudInfo, PointCloudLayer, PointCloudStats, Resolve,
};
use isard_rhi::memory::Gpu;
use std::rc::Rc;

/// The engine's side of a point cloud layer: its clock, its console, a frame asked for now or later (`redraw`)
struct EngineHost {
    redraw: Rc<dyn Fn()>,
}

impl isard_layers::lidar::layer::Host for EngineHost {
    fn now(&self) -> f64 {
        crate::host::now()
    }

    fn redraw(&self) {
        (self.redraw)();
    }

    fn redraw_at(&self, at: f64) {
        let redraw = self.redraw.clone();
        let delay = at - crate::host::now();

        crate::host::spawn(async move {
            if delay > 0.0 {
                crate::host::sleep(delay).await;
            }
            redraw();
        });
    }

    fn error(&self, message: &str) {
        crate::host::error(message);
    }

    fn warn(&self, message: &str) {
        crate::host::warn(message);
    }
}

impl<L: LayerState + ?Sized, C> crate::map::Map<L, C> {
    /// Adds the point cloud of the file at `url` (none: its files set later) over the map's other layers, drawn through
    /// `gpu`, its files' CRS as `crs` resolves them and says of their altitudes, loaded by the map's point cloud tasks
    /// (`redraw` called when something arrives); returns its id. Every backend adds its layers so: wgpu's
    /// (`addPointCloud`), Metal's
    ///
    /// # Errors
    ///
    /// The layer's palette and ramp could not be made on the GPU
    pub fn add_point_cloud(
        &mut self,
        gpu: &dyn Gpu,
        url: Option<String>,
        crs: (Resolve, PointCloudCrs),
        redraw: &Rc<dyn Fn()>,
    ) -> Result<u32, String>
    where
        Box<L>: From<PointCloudLayer>,
    {
        let host = Rc::new(EngineHost { redraw: redraw.clone() });
        let layer = PointCloudLayer::new(gpu, url, crs, self.point_cloud_tasks.clone(), host)?;

        Ok(self.layers.add(crate::map::Slot::Layer(Box::from(layer))))
    }

    /// The point cloud layer `id`, whatever wraps it
    #[must_use]
    pub fn point_cloud(&self, id: u32) -> Option<&PointCloudLayer> {
        self.layers.scene_layer::<PointCloudLayer>(id)
    }

    /// The point cloud layer `id`, to change
    pub fn point_cloud_mut(&mut self, id: u32) -> Option<&mut PointCloudLayer> {
        self.layers.scene_layer_mut::<PointCloudLayer>(id)
    }

    /// What the point clouds' tasks gave, taken in by their layers (the frame's first step)
    pub fn receive_point_clouds(&mut self) {
        for cloud in self.point_clouds_mut() {
            cloud.receive();
        }
    }

    /// Uploads the first point cloud node come from its task through `gpu` (the frame's upload step); whether others
    /// still wait
    pub fn upload_next_point_node(&mut self, gpu: &dyn Gpu) -> bool {
        let frame = self.frame;
        let mut clouds = self.point_clouds_mut().filter(|cloud| cloud.uploads_waiting());
        let Some(first) = clouds.next() else {
            return false;
        };

        first.upload_next(gpu, frame) || clouds.next().is_some()
    }

    /// Its point cloud layers, in their order
    fn point_clouds_mut(&mut self) -> impl Iterator<Item = &mut PointCloudLayer> {
        self.layers.iter_mut().filter_map(|(_, slot)| match slot {
            crate::map::Slot::Layer(layer) => layer.scene_mut()?.downcast_mut::<PointCloudLayer>(),
            crate::map::Slot::Raster(_) => None,
        })
    }
}

/// What a point cloud's frame reads besides the layers' frame: the frame's `number`, the camera `moving`, the map's
/// loading `profile` and GPU `memory`
#[must_use]
pub const fn loading(number: u64, moving: bool, profile: LoadingProfile, memory: Memory) -> Loading {
    Loading {
        number,
        moving,
        mesh_requests: profile.mesh_requests,
        over_budget: memory.held >= memory.budget,
    }
}

/// A point cloud: drawn once (its lit points laid over the frame), its nodes kept within the map's budget, its points
/// numbered node after node in the picking pass
impl LayerState for PointCloudLayer {
    fn repeats(&self) -> bool {
        false
    }

    fn held(&self) -> usize {
        PointCloudLayer::held(self)
    }

    fn unloadable(&self, frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        out.extend(
            self.unloadable_nodes(frame)
                .map(|(used, bytes, node)| (used, bytes, (layer, node as usize))),
        );
    }

    /// Lets go of a node's points (by its node): freed at the next frame
    fn unload(&mut self, node: usize) {
        if let Ok(node) = u32::try_from(node) {
            self.unload_node(node);
        }
    }

    fn pick_nodes(&self) -> Option<isard_graphic_engine::renderer::picking::Nodes> {
        Some(self.pick_numbering().clone())
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// A point cloud as a host drawing through the GPU's memory alone holds it (`Map::add_point_cloud`)
#[cfg(not(target_arch = "wasm32"))]
impl From<PointCloudLayer> for Box<dyn crate::layer::SceneLayer> {
    fn from(layer: PointCloudLayer) -> Self {
        Box::new(layer)
    }
}

/// A point cloud of a host drawing through the GPU's memory alone (natively: Metal): what its tasks gave taken in and
/// its nodes uploaded within the frame's upload time (one at least) as it is prepared, its budgets the map's
#[cfg(not(target_arch = "wasm32"))]
impl crate::layer::SceneLayer for PointCloudLayer {
    /// Without the map's budgets: loaded as they come, kept without limit
    fn prepare(&mut self, frame: &isard_scene::Frame<'_>) -> bool {
        let loading = crate::layer::FrameLoading {
            number: 0,
            moving: false,
            flight: None,
            loading: LoadingProfile::IMMEDIATE,
            memory: Memory {
                held: 0,
                budget: usize::MAX,
            },
            uploads_until: crate::host::now() + LoadingProfile::IMMEDIATE.upload_budget_ms,
        };

        self.prepare_loading(frame, &loading)
    }

    fn prepare_loading(&mut self, frame: &isard_scene::Frame<'_>, loading: &crate::layer::FrameLoading<'_>) -> bool {
        self.receive();
        while self.upload_next(frame.gpu, loading.number) && crate::host::now() < loading.uploads_until {}

        let loading = self::loading(loading.number, loading.moving, loading.loading, loading.memory);

        PointCloudLayer::prepare(self, frame, &loading)
    }

    fn list(
        &self,
    ) -> (
        &isard_graphic_engine::renderer::draw::DrawList,
        &dyn isard_graphic_engine::renderer::draw::Resources,
    ) {
        (PointCloudLayer::list(self), self)
    }
}
