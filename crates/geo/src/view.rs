//! What the camera sees: the camera and its projections (`camera`), the tiles in view (`tiles`), the page table of a
//! tile pool over an extent (`page`), where the layers over the ground are anchored (`anchor`)

pub mod anchor;
pub mod camera;
pub mod page;
pub mod tiles;
