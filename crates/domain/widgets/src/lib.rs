//! The logic of the map's widgets, without drawing them: what a widget shows, computed once for the web's DOM, the
//! native application and the generated packages, which draw it and read the gestures on it.
//!
//! - `scale`: the scale bar, a round length and its width on the screen (`ScaleBar`), its text
//! - `coordinates`: the coordinates control's text, a position in a CRS, UTM or MGRS (`CoordinatesText`)
//!
//! Neither `isard-map` nor `isard-layers` imports this crate (`docs/contribute/target.md`, "Widgets").

#![forbid(unsafe_code)]

pub mod coordinates;
pub mod scale;
