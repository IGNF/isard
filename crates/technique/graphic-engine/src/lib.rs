//! How isard draws and computes, without knowing the map's rules: no reference system, no service, no date, no data
//! format with a map's meaning, no MapLibre style. The domain crates set its parameters; it never imports them. It draws
//! in the Web Mercator square and in ECEF; only `scene::flow` holds longitudes and latitudes, the axes of the field that
//! carries its particles.
//!
//! - `formats`: the generic formats, read without giving a map's meaning to what they hold (glTF, meshopt, Draco,
//!   KTX2, texture compression, protobuf)
//! - `renderer`: what is done with the data before the GPU draws them: the draw lists, the materials, the frame graph,
//!   the styles of a vector tile's features packed into texels
//! - `scene`: what to draw, without a GPU: fills triangulated and lines cut into pieces, rings and lines cut to a tile,
//!   lines simplified, a model's rig posed
//! - `shaders`: every WGSL module the backends make (`Shader`), one source for wgpu and Metal
//! - `spatial`: the `SpatialTree`, the one tree of every hierarchical source, in columns
//! - `streaming`: the traversal of a `SpatialTree` by error on screen, the nodes drawn while others load, the requests,
//!   their cancellation and retries, the contents kept within a budget; the `Source` and `View` traits a source's
//!   adapter and a camera implement

#![forbid(unsafe_code)]

pub mod formats;
pub mod renderer;
pub mod scene;
pub mod shaders;
pub mod spatial;
pub mod streaming;
