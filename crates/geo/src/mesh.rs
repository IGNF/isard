//! Geometry made ready for the GPU: polygons as triangles and prisms (`shapes`), lines and network edges as pieces
//! sorted by grid square (`pieces`), a network layer's style and levels of detail (`network`), points sorted the same
//! way (`points`), the fills and lines of a vector tile sublayer by sublayer (`vector_tiles`), the style layers of a
//! layer of vector tiles (`vector_layer`)

pub mod network;
pub mod pieces;
pub mod points;
pub mod shapes;
pub mod vector_layer;
pub mod vector_tiles;
pub mod volumes;
