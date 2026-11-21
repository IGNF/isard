//! Analysis: what the scene shows from points, the viewshed of observers (`viewshed`), lines of sight between two
//! points (`sight`), the clipping volume cutting the 3D layers (`clip`). The engines draw the solid scene's depth from the points; here what the page sets and the views
//! drawn.

pub mod clip;
pub mod sight;
pub mod viewshed;
