//! What the camera sees, the camera itself being `isard_map::camera`: the sun over the local frame
//! (`sun`); the tiles in view are `isard_map::camera::tiles`'s. Where the layers over the ground are anchored is
//! `isard_graphic_engine::renderer::overlay` and `isard_map::camera::visible`

pub mod sun;
