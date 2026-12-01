//! The engine's second renderer: Metal without wgpu (#529). It draws the draw lists the layers make
//! (`isard_graphic_engine::renderer::draw`) on the Metal backend of `isard-rhi` (its device, its GPU memory, the WGSL
//! translated to the Metal Shading Language by naga, the pipelines made from their descriptions). Its proof: the
//! native scenes drawn by both renderers and compared image by image.
//!
//! What stays here walks a frame's graph on Metal (`draw`) and gives the raster sources their images (`raster`); it
//! goes with the frame function of `isard-graphic-engine::renderer` (slice 5 of the migration,
//! `docs/contribute/target.md`); Apple's systems only.

#[cfg(target_vendor = "apple")]
pub mod draw;
#[cfg(target_vendor = "apple")]
pub mod raster;
