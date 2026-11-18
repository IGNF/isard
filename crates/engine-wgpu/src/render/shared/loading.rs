//! The loading state of the tiles of the layers loaded by tree (3D Tiles, point clouds: `isard_core::loading`), their
//! downloads on this thread cancelled by the host's abort (`host::Abort`)

#[cfg(target_arch = "wasm32")]
pub use isard_core::loading::{COOLDOWN_MS, Resident, root_retry_delay};
pub use isard_core::loading::{Memory, Unloadable, over_budget};

/// A tile's loading state
#[cfg(target_arch = "wasm32")]
pub type State<M> = isard_core::loading::State<M, crate::host::Abort>;
/// The loading states of a tree's tiles
#[cfg(target_arch = "wasm32")]
pub type States<M> = isard_core::loading::States<M, crate::host::Abort>;
/// A request in flight
#[cfg(target_arch = "wasm32")]
pub type Loading = isard_core::loading::Loading<crate::host::Abort>;
