//! isard's scene without a GPU (#529): the layers' state and what they prepare each frame, their draws said in the
//! core's draw lists (`isard_core::draw`) and what they keep on the GPU held by handle through its memory port
//! (`draw::gpu`). A backend draws them: `isard-wgpu` on WebGPU, `isard-metal` on Metal, another one (Vulkan, DirectX
//! 12, a host's engine) from the same lists and the same descriptions. Nothing here names an API.
//!
//! Cut as the core is, by trade (`scripts/lint/trades.json`): its layers in their trade's folder, the extrusions
//! (`city::extrusions`), the network (`networks::network`), the flows (`weather::flow`), the labels (`cartography::symbols`), the vector tiles (`cartography::vectors`), the circles, lines and fills
//! (`data::circles`, `data::lines`, `data::fills`), the volumes (`city::volumes`), the point clouds' points (`lidar::points`); at the root the base, which no trade's layer is
//! without: the backdrop (`backdrop`: space, the plane's sky, the globe's sphere), the sun's shadows and the night (`shadows`), the page's effects over the frame (`effects`), a raster source's tiles (`raster`), the ground's draws of raster stacks and relief (`ground`), what the layers over the ground share (their
//! feature tables, `features`; their anchor and page tables are `isard_graphic_engine::renderer::overlay`, the tables
//! of their fills over the relief `isard_graphic_engine::scene::prisms`), a frame's state (`Frame`); the frame is walked from its graph by `isard_graphic_engine::renderer::frame`. The other layers join it as their steps of #529 move them out of `isard-wgpu`.

pub mod backdrop;
pub mod cartography;
pub mod city;
pub mod custom;
pub mod data;
pub mod depth_copy;
pub mod effects;
pub mod features;
pub mod ground;
pub mod lidar;
pub mod networks;
pub mod raster;
pub mod shadows;
pub mod weather;

/// What a layer of the scene reads to prepare a frame (`isard_graphic_engine::renderer::frame::LayerFrame`): the
/// map's view and the relief's altitudes kept on the CPU
pub type Frame<'a> = isard_graphic_engine::renderer::frame::LayerFrame<'a, isard_map::camera::View, KeptAltitudes>;

use isard_layers::relief::kept::KeptAltitudes;
