//! The city's exports: the buildings extruded from their footprints (`extrusions`), the 3D Tiles (`tiles3d`), the
//! models placed one by one (`models`) or by a vector tile's data (`placed`: trees, street lamps, furniture), both with
//! their images prepared by the page's workers (`prepared_image`), the volumes standing on the ground (`volumes`)

pub mod extrusions;
pub mod models;
pub mod placed;
#[cfg(target_arch = "wasm32")]
pub mod prepared_image;
pub mod tiles3d;
pub mod volumes;
