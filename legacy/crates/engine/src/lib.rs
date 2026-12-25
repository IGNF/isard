//! isard's engine without a GPU: what `isard-wgpu` and the native app's Metal mode drive, being emptied step by step
//! (#538). What is left: what a backend holds beside the map of `isard-map` (`map`), how a host holds the map's layers (`layer`: the contract is
//! `isard_map::map::layer::Layer`, the budgets `isard_graphic_engine::streaming::budgets`), the vector tiles streamed
//! over the tree of their source (`vector_tiles`).

pub mod api;
pub mod layer;
pub mod map;
pub mod point_clouds;
mod vector_masks;
pub mod vector_tiles;
