//! What the camera sees, the camera itself being `isard_map::camera`: the tiles in view (`tiles`), the sun over the
//! local frame (`sun`), the six views of a cube round a point (`cube`). Where the layers over the ground are anchored is
//! `isard_graphic_engine::renderer::overlay` and `isard_map::camera::visible`

pub mod cube;
pub mod sun;
pub mod tiles;
