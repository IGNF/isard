//! isard's engine without a GPU: what `isard-wgpu` and the native app's Metal mode drive, being emptied step by step
//! (#538). What is left: the map's layers and its frame's steps (`map`), a renderer's layer as the map holds it
//! (`layer`), the calls a host hands the layers' data through (`api`), and the areas where 3D Tiles hide the vector
//! tiles' buildings (`vector_masks`).

pub mod api;
pub mod layer;
pub mod map;
mod vector_masks;
