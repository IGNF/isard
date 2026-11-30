//! Polygons as triangles, for the fill layers: their triangulation moved to the target
//! (`isard_graphic_engine::scene::shapes`, re-exported here for the former base's callers). What stays here:
//! `pick` (the polygons as the picking tests them, the prisms' range) and `prisms` (the heights of a fill's prism over
//! the relief).

mod pick;
pub mod prisms;

pub use isard_graphic_engine::scene::shapes::*;
pub use pick::{Pick, contains, picks_of, prism_range};
