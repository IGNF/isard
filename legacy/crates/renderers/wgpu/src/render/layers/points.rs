//! Point cloud layer on wgpu: the map's (`isard_engine::point_clouds`, `isard_layers::lidar::layer`: its files and
//! nodes streamed, loaded and uploaded, its draws listed for the graphic engine's `renderer::points` and `edl`), drawn
//! here by the renderer's walk like every list; a point picked read back from its node's wgpu buffer.
//!
//! - `bindings`: the JavaScript API, and the same natively

mod bindings;

use crate::layer::{Frame, Layer, PickDetail};
use isard_graphic_engine::renderer::draw::{DrawList, Resources};
use isard_graphic_engine::renderer::picking::Hit;

#[cfg(target_arch = "wasm32")]
pub(crate) use bindings::point_js;

/// The map's point cloud layer
pub type Cloud = isard_layers::lidar::layer::PointCloudLayer;

/// A point cloud drawn by wgpu: the map's (`Cloud`, its settings read and set through it)
pub struct PointCloudLayer {
    cloud: Cloud,
}

/// The map's layer drawn by wgpu, as the engine's map holds it (`Map::add_point_cloud`)
impl From<Cloud> for Box<dyn Layer> {
    fn from(cloud: Cloud) -> Self {
        Box::new(PointCloudLayer { cloud })
    }
}

isard_engine::delegate_state!(PointCloudLayer, cloud);

impl Layer for PointCloudLayer {
    /// Streams, loads, prepares the draws (the map's layer; what its tasks gave is taken in at the frame's first step,
    /// its nodes uploaded at its upload step); true while nodes are loading
    fn prepare(&mut self, frame: &Frame) -> bool {
        let scene = frame.scene();
        let loading = isard_engine::point_clouds::loading(frame.number, frame.moving, frame.loading, frame.memory);

        self.cloud.prepare(&scene, &loading)
    }

    fn draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some((self.cloud.list(), &self.cloud))
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some((self.cloud.list(), &self.cloud))
    }

    fn pick_bytes(&self, hit: &Hit, shared: &crate::render::Shared) -> Option<(wgpu::Buffer, u64, u64)> {
        let (buffer, offset, length) = self.cloud.picked_vertex(hit)?;

        Some((shared.memory.objects().buffer(buffer).clone(), offset, length))
    }

    fn describe_pick(&self, hit: &Hit, bytes: &[u8]) -> Option<PickDetail> {
        let point = self.cloud.point(hit, bytes)?;

        #[cfg(target_arch = "wasm32")]
        return Some(point_js(&point));
        #[cfg(not(target_arch = "wasm32"))]
        return Some(PickDetail::Point(point));
    }
}
