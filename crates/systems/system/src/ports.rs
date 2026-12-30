//! The ports: what isard asks of the outside world, one trait each, implemented by `web` and `native` (or by an
//! application that brings its own)

pub mod cache;
pub mod clock;
pub mod fetch;
pub mod image_decode;
pub mod tasks;
pub mod video_decode;
