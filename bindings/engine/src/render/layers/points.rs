//! Point cloud layer on wgpu: the map's (`isard_layers::lidar::layer`: its files and
//! nodes streamed, loaded and uploaded, its draws listed for the graphic engine's `renderer::points` and `edl`), drawn
//! here by the renderer's walk like every list; a point picked read back from its node's wgpu buffer.
//!
//! - `bindings`: the JavaScript API, and the same natively

mod bindings;

#[cfg(target_arch = "wasm32")]
pub(crate) use bindings::point_js;

/// The map's point cloud layer
pub type Cloud = isard_layers::lidar::layer::PointCloudLayer;

/// What a point cloud says of its point picked, as the engine keeps it until the page asks (`pointCloudFeature`)
pub(crate) fn point_detail(point: &isard_layers::lidar::pick::PointCloudPoint) -> crate::layer::PickDetail {
    #[cfg(target_arch = "wasm32")]
    return point_js(point);
    #[cfg(not(target_arch = "wasm32"))]
    return crate::layer::PickDetail::Point(point.clone());
}
