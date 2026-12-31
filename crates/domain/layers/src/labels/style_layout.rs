//! Where each part of a label's style lies among its `LABEL_FLOATS`: the layers write it (`tile`), the placement reads
//! it (`placement::build`).

use std::ops::Range;

/// Fill RGBA, halo RGBA
pub const COLORS: Range<usize> = 0..8;
/// Halo width (CSS pixels)
pub const HALO_WIDTH: usize = 8;
/// Flags (`flag`)
pub const FLAGS: usize = 9;
/// Direction (Mercator, two floats)
pub const DIRECTION: usize = 10;
/// The text's scale as zoom stops
pub const TEXT_SIZE: Range<usize> = 12..20;
/// The icon's box
pub const ICON_BOX: Range<usize> = 20..24;
/// The icon's color
pub const ICON_COLOR: Range<usize> = 24..28;
/// The icon's scale as zoom stops
pub const ICON_SIZE: Range<usize> = 28..36;
/// Height over the ground (metres)
pub const HEIGHT: usize = 36;
/// The text's number in the layer (an icon alone: that of an empty text)
pub const TEXT_NUMBER: usize = 37;
/// The distance within which the same text does not show again (CSS pixels, 0: no limit)
pub const REPEAT_DISTANCE: usize = 38;
