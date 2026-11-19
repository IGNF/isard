//! What the camera sees: the camera and its projections (`camera`), the tiles in view (`tiles`), where the layers over
//! the ground are anchored (`anchor`), the sun over the local frame (`sun`), the six views of a cube round a point
//! (`cube`)

pub mod anchor;
pub mod camera;
pub mod cube;
pub mod sun;
pub mod tiles;
