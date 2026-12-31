//! Domain · visibility — what the scene shows from points: the viewshed of observers (`viewshed`), lines of sight
//! between two points (`sight`), and the clipping volume cutting the 3D layers (`clip`). Here what the page sets and
//! the views drawn; the renderer draws the solid scene's depth from the points. What the map
//! measures by drawing (what stands at a position, a line of sight, the camera's questions) is `probe`'s. The public
//! API is declared in `api`.

#[cfg(isard_api)]
pub mod api;
pub mod clip;
pub mod probe;
pub mod sight;
pub mod viewshed;

/// The color of what is seen, when the page gives none
const VISIBLE: &str = "#2f9e44";
/// The color of what is hidden, when the page gives none
const HIDDEN: &str = "#e03131";
