//! Vector tiles drawn as geometry on wgpu: the scene's layer (`isard_layers::vector_tiles::drawn`: its tiles, its
//! sublayers, its draw list and its lists off the frame: its fills and lines into the ground's pages),
//! drawn from the scene's lists by the renderer's `encode`. The JavaScript API is in `bindings`, the style's loading for
//! the page in `style`, the expressions it asks for the features it lists itself in `expressions`.

pub(crate) mod bindings;
#[cfg(target_arch = "wasm32")]
mod expressions;
#[cfg(target_arch = "wasm32")]
mod style;
