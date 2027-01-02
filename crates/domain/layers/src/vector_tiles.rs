//! Vector tiles: a source's tiles of features, cut into the map's tiles and drawn by a MapLibre style.
//!
//! - `api`: the vector layer of the public API, declared for wasm-facade (never compiled)
//! - `basic_style`: a plain style for vector tiles known only by their layers' names (`basicStyle`)
//! - `regrid`: the tiles of a source in another grid (Lambert-93, a polar grid…) recomposed into Web Mercator tiles
//! - `source`: the source's tiles as the quadtree the engine streams (`graphic_engine::streaming`), and a tile past
//!   the source's deepest level, cut from its tile there (overzoom)
//! - `layer`: a layer's style as the application changed it, what each change asks of its tiles (rules, styles, a new
//!   cut), and the same style as their tasks read it
//! - `drawn`: the layer drawn as geometry: its style layers' rules at each frame's zoom, its source's tree and the tile
//!   each node holds, its draw lists into the frame and into the ground's pages
//! - `loading`: the loading of a map's vector tile layers: their tiles streamed over their source's tree, asked of
//!   their tasks (where they are prepared, the style's versions), restyled, uploaded within the frame's budget, their
//!   labels shown
//! - `rules`: the rules a vector layer draws its style layers by, and which of its lines glow at night (streets)
//! - `styles`: the styles of a tile's features, style layer after style layer, as `vectors()` draws them
//! - `geometry`: the styled features cut to the tile, in Mercator, then made ready for the GPU (fills triangulated, lines
//!   in pieces, buildings extruded)
//! - `style_layers`: a layer's style layers in its tiles: their translation on the ground, their patterns' origin, their
//!   features' and parts' ranges
//! - `pick`: a picked feature read from its source tile's bytes, kept engine-side with the tile
//! - `task`: a tile asked of the `Tasks` port: its input, the one function the workers and the native threads run (the
//!   tile read, styled, cut, made ready for the GPU), and its result, packed in one buffer the engine reads without a
//!   copy

#[cfg(isard_api)]
pub mod api;
pub mod basic_style;
pub mod drawn;
pub mod geometry;
pub mod layer;
pub mod loading;
pub mod pick;
pub mod regrid;
pub mod rules;
pub mod source;
pub mod source_tiles;
pub mod style_layers;
pub mod styles;
pub mod task;
