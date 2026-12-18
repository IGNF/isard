//! Domain · visibility — what the scene shows from points: the viewshed of observers (`viewshed`), lines of sight
//! between two points (`sight`), and the clipping volume cutting the 3D layers (`clip`). Here what the page sets and
//! the views drawn; the renderer draws the solid scene's depth from the points. The public API is declared in `api`.

#[cfg(isard_api)]
pub mod api;
pub mod clip;
pub mod sight;
pub mod viewshed;
