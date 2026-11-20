//! The data's layers in the scene: the features drawn from GeoJSON and the other formats (`circles`, their points as
//! discs; `lines`, their polylines; the fills and volumes join them as #529's step 8 moves them out of `isard-wgpu`).

pub mod circles;
pub mod fills;
pub mod lines;
pub mod volumes;
