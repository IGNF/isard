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
/// Raster layers composited in one draw of the ground (its instance's attributes: 3 a layer and 4 more, of WebGL2's 16)
pub const STACK: usize = 4;
/// Floats of an instance of the ground (a tile): its rect on the plane (4) and in Mercator (4), then a layer's
/// (`cache::Sample::write`: 11 each), then its heights: offset (2), scale (1) and slot (1) in the elevation pool
pub const INSTANCE: usize = 8 + STACK * 11 + 4;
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
