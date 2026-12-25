//! isard's engine without a GPU: what both renderers drive (`isard-wgpu`, `isard-metal`), being filled step by step
//! (#538). For now its host: `isard_system`'s clock, tasks and warnings, and a raster source's requests and decoded images in
//! a browser (`host::web`) and natively (`host::native`), a renderer copying an image into its textures its own way; how a host
//! holds the map's layers (`layer`: the contract is `isard_map::map::layer::Layer`, the budgets
//! `isard_graphic_engine::streaming::budgets`); the vector tiles streamed over the tree of their source (`vector_tiles`); a model
//! layer's domain layer beside its model on the GPU and its drape (`models`); the images in the scene (`imagery`).

pub mod api;
pub mod flows;
pub mod host;
pub mod imagery;
pub mod layer;
pub mod map;
pub mod models;
pub mod point_clouds;
pub mod probe;
pub mod raster;
pub mod sights;
pub mod symbols;
pub mod tiles3d;
mod vector_masks;
pub mod vector_tiles;
pub mod viewshed;
