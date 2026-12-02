//! The loading state of the tiles of the layers loaded by tree (3D Tiles, point clouds: `isard_core::loading`), their
//! downloads on this thread cancelled by the host's abort (`host::Abort`)

pub use isard_core::loading::{COOLDOWN_MS, Resident, root_retry_delay};
pub use isard_core::loading::{Memory, Unloadable, over_budget};

/// A tile's loading state
pub type State<M> = isard_core::loading::State<M, crate::host::Abort>;
/// The loading states of a tree's tiles
pub type States<M> = isard_core::loading::States<M, crate::host::Abort>;
/// A request in flight
pub type Loading = isard_core::loading::Loading<crate::host::Abort>;

/// How tiles load and show: the engine's two profiles
#[derive(Clone, Copy, Debug)]
pub struct LoadingProfile {
    /// New tiles fade in over their stand-in during this time (ms); 0: they show at once
    pub fade_ms: f64,
    /// During a camera flight, the rasters' levels flown through are skipped (Cesium's skip LOD; the 3D Tiles' always)
    pub skip_levels_in_flight: bool,
    /// While the camera moves, covered tiles off the screen center wait (foveated loading)
    pub defer_off_center: bool,
    /// Time a frame spends uploading arrived tiles to the GPU, all layers together (ms; at least one tile per layer)
    pub upload_budget_ms: f64,
    /// Requests in flight per raster layer at most
    pub raster_requests: usize,
    /// Requests in flight per 3D Tiles layer at most
    pub mesh_requests: usize,
}

impl LoadingProfile {
    /// Everything visible loads and shows as soon as it arrives (the default)
    pub const IMMEDIATE: Self = Self {
        fade_ms: 0.0,
        skip_levels_in_flight: false,
        defer_off_center: false,
        upload_budget_ms: isard_graphic_engine::renderer::frame::UPLOAD_MS,
        raster_requests: 24,
        mesh_requests: 20,
    };
    /// Fewer downloads while moving, tiles fading in: smoother on slow networks and GPUs
    pub const SMOOTH: Self = Self {
        fade_ms: 200.0,
        skip_levels_in_flight: true,
        defer_off_center: true,
        upload_budget_ms: 3.0,
        raster_requests: 16,
        mesh_requests: 12,
    };
}
