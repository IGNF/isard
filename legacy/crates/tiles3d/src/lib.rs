//! 3D Tiles' former crate, left with the characterization of the uploads (`tests/uploads.rs`) until slice 20.6 deletes
//! it: the tileset is read by `isard_layers::city::tiles3d::source` and streamed by `isard_graphic_engine::streaming`,
//! the contents loaded as tasks by `isard_layers::city::tiles3d::task` (in a browser through the 3D Tiles module,
//! `bindings/tiles3d`), drawn by `isard_graphic_engine::renderer::tiles3d`.

#![forbid(unsafe_code)]
