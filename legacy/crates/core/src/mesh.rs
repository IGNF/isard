//! Geometry made ready for the GPU, what the target's `isard_graphic_engine::scene` does not hold yet: points sorted
//! by grid square (`points`), volumes between a floor and a ceiling (`volumes`: airspace, corridors, range rings), the mesh of a ground
//! tile (`tile_grid`)

pub mod points;
pub mod tile_grid;
pub mod volumes;
