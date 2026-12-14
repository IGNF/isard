//! isard's engine on `wgpu`: in WebAssembly through WebGPU; natively through Vulkan, Metal or DirectX 12. The CPU
//! crates shared (`isard-core`: the camera, the tiles, the meshes). What it asks of its host (the clock, the requests,
//! the decoded images) goes through `host`: the browser's in WebAssembly, the native one elsewhere (headless frames
//! read back, `host::native::Headless`).

pub(crate) mod engine;
/// The engine's host (`isard_engine::host`): its clock, tasks, network and images
pub use isard_engine::host;
#[cfg(target_arch = "wasm32")]
mod js;
mod layer;
mod render;

pub use engine::{Engine, PickAnswer};
#[cfg(not(target_arch = "wasm32"))]
pub use isard_layers::lidar::{
    files::PointCloudFile,
    style::{CLASSIFICATIONS, ClassStyle, ELEVATION_RAMP},
};
#[cfg(not(target_arch = "wasm32"))]
pub use lidar::stream::{ColorBy, Style as PointStyle};
/// The point clouds' natively: the CRS the application resolves, its style, what a cloud says of itself, its
/// counters, a point picked (the page's `PointCloudCrs`, `PointCloudStyle`, `PointCloudInfo`, `PointCloudStats`,
/// `PointCloudPoint`); the default classes and ramp, and the style's parts (`isard_layers::lidar::style`, `isard_lidar::stream`)
#[cfg(not(target_arch = "wasm32"))]
pub use render::layers::points::copc::{
    FilesSource, Inverse, OwnFiles, PointCloudCrs, PointCloudInfo, PointCloudPoint, PointCloudStats, PointCloudStyle,
    Resolve,
};
