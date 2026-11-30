//! Geometry made ready for the GPU, shared by the trades: polygons as triangles and prisms (`shapes`), lines and
//! network edges as pieces sorted by grid square (`pieces`) and polylines made into them (`polylines`), the first two
//! and the third built by the target (`isard_graphic_engine::scene`) and re-exported, points sorted the same way
//! (`points`), volumes between a floor and a ceiling (`volumes`: airspace, corridors, range rings), the mesh of a
//! ground tile (`tile_grid`)

pub mod pieces;
pub mod points;
pub mod polylines;
pub mod shapes;
pub mod tile_grid;
pub mod volumes;
