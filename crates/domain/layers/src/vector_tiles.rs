//! Vector tiles: a source's tiles of features, cut into the map's tiles and drawn by a MapLibre style.
//!
//! - `api`: the vector layer of the public API, declared for wasm-facade (never compiled)
//! - `known_styles`: the vector styles isard knows by name (`data/vector-styles.json`)
//! - `basic_style`: a plain style for vector tiles known only by their layers' names (`basicStyle`)
//! - `mvt`: a Mapbox Vector Tile (MVT 2.1) read into columns, the one reader of isard: the SDK's workers through the
//!   vector tiles module (`isard_vector_tiles_bg.wasm`), the native application and the `LiDAR` HD index alike
//! - `mvt_writer`: a vector tile written, for one made from others
//! - `regrid`: the tiles of a source in another grid (Lambert-93, a polar grid…) recomposed into Web Mercator tiles
//! - `source`: the source's tiles as the quadtree the engine streams (`graphic_engine::streaming`), and a tile past
//!   the source's deepest level, cut from its tile there (overzoom)
//! - `layer`: a layer's style as the application changed it, what each change asks of its tiles (rules, styles, a new
//!   cut), and its tasks (where its tiles are prepared, the style's versions, the tiles asked and restyled)
//! - `drawn`: the layer drawn as geometry: its style layers' rules at each frame's zoom, its source's tree and the tile
//!   each node holds, its draw lists into the frame and into the ground's pages
//! - `loading`: the loading of a map's vector tile layers: their tiles streamed over their source's tree, asked of
//!   their tasks, uploaded within the frame's budget, their labels shown
//! - `rules`: the rules a vector layer draws its style layers by, and which of its lines glow at night (streets)
//! - `styles`: the styles of a tile's features, style layer after style layer, as `vectors()` draws them
//! - `cut`: the styled features cut to the tile, in Mercator
//! - `mesh`: the cut tile made ready for the GPU (fills triangulated, lines in pieces, buildings extruded)
//! - `style_layers`: a layer's style layers in its tiles: their translation on the ground, their patterns' origin, their
//!   features' and parts' ranges
//! - `pick`: a picked feature read from its source tile's bytes, kept engine-side with the tile
//! - `prepare`: the task that prepares a tile for the engine in one call: read, styled, cut, made ready for the GPU
//! - `packed`: a prepared tile in one buffer, handed to the engine in one call and read there without a copy
//! - `task`: a tile asked of the `Tasks` port (its input, the style broadcast to the workers) and the one function
//!   the workers and the native threads run

#[cfg(isard_api)]
pub mod api;
pub mod basic_style;
pub mod cut;
pub mod drawn;
pub mod known_styles;
pub mod layer;
pub mod loading;
pub mod mesh;
pub mod mvt;
pub mod mvt_writer;
pub mod packed;
pub mod pick;
pub mod prepare;
pub mod regrid;
pub mod rules;
pub mod source;
pub mod source_tiles;
pub mod style_layers;
pub mod styles;
pub mod task;
