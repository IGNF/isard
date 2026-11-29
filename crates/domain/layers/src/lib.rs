//! The data types the map displays and their sources, each in its module: what to show and by which rules. The
//! engine (`isard-graphic-engine`) draws them; a module here sets its parameters and does not rewrite it.
//!
//! - `vector_tiles`: vector tiles, today their reading (MVT 2.1) into columns
//!
//! The other modules (`maplibre_style`, `labels`, `city`, `lidar`, `fields`, `imagery`, `backdrop`, `relief`,
//! `feature_layers`, `xyz`) come here as they are ported: see `docs/contribute/target.md`.

#![forbid(unsafe_code)]

pub mod vector_tiles;
