//! The city's layers in the scene: the extrusions (`extrusions`), their blocks raised from polygons; the models
//! (`models`), a glTF mesh (`meshes`) drawn at many positions; the 3D Tiles' meshes and points (`tiles3d`), a mesh a
//! tile; the volumes (`volumes`), polygons between a floor and a ceiling (airspace).

pub mod extrusions;
pub mod images;
pub mod meshes;
pub mod models;
pub mod splats;
pub mod tiles3d;
pub mod volumes;
