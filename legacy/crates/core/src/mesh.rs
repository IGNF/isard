//! Geometry made ready for the GPU, what the target's `isard_graphic_engine::scene` does not hold yet: the polygons'
//! picking and prisms' heights (`shapes`), the squares of lines in view (`pieces`), points sorted by grid square
//! (`points`), volumes between a floor and a ceiling (`volumes`: airspace, corridors, range rings), the mesh of a ground
//! tile (`tile_grid`)

pub mod pieces;
pub mod points;
pub mod shapes;
pub mod tile_grid;
pub mod volumes;
