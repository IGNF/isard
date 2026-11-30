//! Vector tiles: a source's tiles of features, cut into the map's tiles and drawn by a MapLibre style.
//!
//! - `mvt`: a Mapbox Vector Tile (MVT 2.1) read into columns, the one reader of isard: the SDK's workers through the
//!   vector tiles module (`isard_vector_tiles_bg.wasm`), the native application and the `LiDAR` HD index alike
//!
//! - `source`: a tile past the source's deepest level, cut from its tile there (overzoom)
//! - `styles`: the styles of a tile's features, style layer after style layer, as `vectors()` draws them
//!
//! The rest of the slice (the source and its overzoom, the cut, the task that makes a tile ready) comes here as it is
//! ported: see `docs/contribute/target.md`.

pub mod mvt;
pub mod source;
pub mod styles;
