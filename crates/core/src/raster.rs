//! The bookkeeping of the raster tiles, shared by the engines: which tile is in which slot of a pool and what to draw
//! and load each frame (`cache`), what arrives in a tile made ready for the pool and the URL of a tile (`data`), what
//! a layer's mask leaves of a tile (`mask`). Pure logic, the time given by the caller: tested natively.

pub mod cache;
pub mod data;
pub mod mask;

/// Side of a raster tile, pixels
pub const TILE: i32 = 256;
/// Levels searched below a missing tile for stand-ins
pub const DESCENDANT_LEVELS: u8 = 3;
/// After its last retry, a tile that kept failing is asked again after this delay (ms), doubled at each new failure
/// up to `COOLDOWN_MAX_MS`
pub const COOLDOWN_MS: f64 = 2_000.0;
/// The longest cooldown (ms)
pub const COOLDOWN_MAX_MS: f64 = 30_000.0;
/// When nothing covers a tile yet, a tile this many levels coarser is loaded first: it arrives fast and covers the
/// area while the fine tiles load (shallow tiles first, like 3DTilesRendererJS)
pub const COVER_LEVELS: u8 = 2;
/// Side of the copy of an elevation tile kept on the CPU, to know the altitude under a point
pub const CPU_HEIGHTS: usize = 32;
/// Side of the grid of lowest and highest altitudes kept on the CPU for an elevation tile (blocks of 32 pixels): how
/// high the ground may stand over an area (`Cache::height_range`)
pub const RANGE_CELLS: usize = 8;
