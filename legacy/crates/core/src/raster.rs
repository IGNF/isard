//! The pool of the raster tiles, in the base because the ground's imagery, the relief and the layers draped on it share
//! it: which tile is in which slot of a pool and what to draw and load each frame (`cache`), a tile's URL and the
//! coarse copy of its altitudes kept on the CPU (`data`), what a layer's mask leaves of a tile (`mask`), the page
//! table of a pool over an extent (`page`). The altitudes themselves are the relief's (`relief`). Pure logic, the time
//! given by the caller: tested natively.

pub mod cache;
pub mod data;
pub mod mask;
pub mod page;

/// Side of a raster tile, pixels
pub const TILE: i32 = 256;
/// Levels searched below a missing tile for stand-ins
pub const DESCENDANT_LEVELS: u8 = 3;
/// After its last retry, a tile that kept failing is asked again after the streaming's backoff (one for every tile
/// source): `RETRY_FIRST_MS` (1 s), doubled at each new failure up to `RETRY_MAX_MS` (30 s)
pub use isard_graphic_engine::streaming::{RETRY_FIRST_MS as COOLDOWN_MS, RETRY_MAX_MS as COOLDOWN_MAX_MS};
/// When nothing covers a tile yet, a tile this many levels coarser is loaded first: it arrives fast and covers the
/// area while the fine tiles load (shallow tiles first, like 3DTilesRendererJS)
pub const COVER_LEVELS: u8 = 2;
/// Side of the copy of an elevation tile kept on the CPU, to know the altitude under a point
pub const CPU_HEIGHTS: usize = 32;
/// Side of the grid of lowest and highest altitudes kept on the CPU for an elevation tile (blocks of 32 pixels): how
/// high the ground may stand over an area (`Cache::height_range`)
pub const RANGE_CELLS: usize = 8;
