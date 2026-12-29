//! The labels: what a map labels and with what glyphs. The texts and icons of the features'
//! attributes, the rules along lines, the priorities, the glyph ranges read (`glyphs`), the symbol layers placed
//! together (`placing`). See `docs/contribute/domain.md`, rule 8 (the shaping is
//! `isard-graphic-engine::scene::text`'s, the atlas and the collisions on screen the renderer's).
//!
//! - `candidates`: what a vector tile labels, in style terms, at which places
//! - `pole`: where a polygon's label stands: its inner point the farthest from its outline
//! - `glyphs`: `MapLibre`'s glyph ranges read, each glyph's metrics and signed distances
//! - `tile`: a vector tile's labels as its task gives them, shaped with the glyph ranges it fetches
//! - `features`: a GeoJSON symbol layer's labels, from its features' style as the page evaluated it, shaped as a tile's
//! - `placement`: a symbol layer's labels, where each lands on screen and which fit in the collision grid the symbol
//!   layers share (`isard-graphic-engine::renderer::collisions`), their fading
//! - `layer`: a symbol layer, its labels' quads and the tables its shader reads, its style
//! - `style_layout`: where each part of a label's style lies in the numbers the two above and `tile` share
//! - `placing`: a map's symbol layers placed together in each frame, over several while the camera moves
//! - `api`: the symbol layer of the public API (`map.addSymbols`), declared for wasm-facade (never compiled)

#[cfg(isard_api)]
pub mod api;
pub mod candidates;
pub mod features;
pub mod glyphs;
pub mod layer;
pub mod placement;
pub mod placing;
mod pole;
mod style_layout;
pub mod tile;
