//! The loading state of the tiles of the layers loaded by tree (3D Tiles, point clouds: `isard_core::loading`), their
//! downloads on this thread cancelled by an abort controller

pub use isard_core::loading::{COOLDOWN_MS, Memory, Resident, Unloadable, over_budget, root_retry_delay};

/// A tile's loading state
pub type State<M> = isard_core::loading::State<M, web_sys::AbortController>;
/// The loading states of a tree's tiles
pub type States<M> = isard_core::loading::States<M, web_sys::AbortController>;
/// A request in flight
pub type Loading = isard_core::loading::Loading<web_sys::AbortController>;
