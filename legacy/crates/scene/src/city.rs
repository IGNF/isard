//! The city's layers in the scene: the extrusions (`extrusions`), their blocks raised from polygons; the volumes
//! (`volumes`), polygons between a floor and a ceiling (airspace). The 3D Tiles' draws are the graphic engine's
//! (`isard_graphic_engine::renderer::tiles3d`).

pub mod extrusions;
pub mod volumes;
