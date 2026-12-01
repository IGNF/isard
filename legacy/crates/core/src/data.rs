//! Data: URLs resolved against their document's (`url`). The Mapbox Vector Tiles, which the native application and
//! the SDK's workers read alike, are read by `isard-layers::vector_tiles::mvt`, on the protobuf reader of
//! `isard-graphic-engine::formats`.

pub use isard_system::url;
