//! The point cloud layers as the engine's map holds them, whatever draws them: `isard_layers::lidar::layer`'s layer
//! added to the map (`Map::add_point_cloud`, wgpu's and Metal's alike), its host the engine's (`host`: the clock, a
//! frame asked for, the console), its tasks the map's (`Map::point_cloud_tasks`), what its tasks gave taken in at the
//! frame's first step and its nodes uploaded at the frame's upload step, its nodes kept within the map's GPU memory
//! budget (`Layer`).

use crate::map::LayerSlots as _;
pub use isard_layers::lidar::layer::{
    FilesSource, Inverse, Loading, OwnFiles, PointCloudCrs, PointCloudInfo, PointCloudLayer, PointCloudStats, Resolve,
};
use isard_map::map::layer::Layer;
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

impl<L: Layer + ?Sized, C> crate::map::Map<L, C> {
    /// Adds the point cloud of the file at `url` (none: its files set later) over the map's other layers, drawn through
    /// `gpu`, its files' CRS as `crs` resolves them and says of their altitudes, loaded by the map's point cloud tasks
    /// (`redraw` called when something arrives), held as its host holds its layers (`hold`); returns its id. Every backend adds its layers so: wgpu's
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
        hold: fn(PointCloudLayer) -> Box<L>,
    ) -> Result<u32, String> {
        let host = Rc::new(EngineHost { redraw: redraw.clone() });
        let layer = PointCloudLayer::new(gpu, url, crs, self.point_cloud_tasks.clone(), host)?;

        Ok(self.layers.add(crate::map::Slot::Layer(hold(layer))))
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
