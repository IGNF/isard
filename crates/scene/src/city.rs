//! The city's layers in the scene: the extrusions (`extrusions`), their blocks raised from polygons; the models
//! (`models`), a glTF mesh (`meshes`) drawn at many positions; the volumes (`volumes`), polygons between a floor
//! and a ceiling (airspace).

pub mod extrusions;
pub mod meshes;
pub mod models;
pub mod volumes;
