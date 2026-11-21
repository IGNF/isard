//! isard's engine on `wgpu`: in WebAssembly through WebGPU, or `wgpu`'s WebGL2 fallback (the `webgl` feature, a module
//! of its own); natively through Vulkan, Metal or DirectX 12. The CPU crates shared (`isard-core`: the camera, the
//! tiles, the meshes). What it asks of its host (the clock, the requests, the decoded images) goes through `host`: the
//! browser's in WebAssembly, the native one elsewhere (headless frames read back, `host::native::Headless`).

pub(crate) mod engine;
mod gpu;
/// The engine's host (`isard_engine::host`): its clock, tasks, network and images
pub use isard_engine::host;
#[cfg(target_arch = "wasm32")]
mod js;
mod layer;
mod render;

pub use engine::{Engine, PickAnswer};
#[cfg(not(target_arch = "wasm32"))]
pub use lidar::{
    files::PointCloudFile,
    stream::{ColorBy, Style as PointStyle},
    style::{CLASSIFICATIONS, ClassStyle, ELEVATION_RAMP},
};
/// The point clouds' natively: the CRS the application resolves, its style, what a cloud says of itself, its
/// counters, a point picked (the page's `PointCloudCrs`, `PointCloudStyle`, `PointCloudInfo`, `PointCloudStats`,
/// `PointCloudPoint`); the default classes and ramp, and the style's parts (`isard_lidar::style`, `stream`)
#[cfg(not(target_arch = "wasm32"))]
pub use render::layers::points::copc::{
    FilesSource, Inverse, OwnFiles, PointCloudCrs, PointCloudInfo, PointCloudPoint, PointCloudStats, PointCloudStyle,
    Resolve,
};
