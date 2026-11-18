//! Lines of sight: whether a point sees another, and where the first surface stands between them. The engines draw the
//! solid scene's depth from the first point looking at the second through a narrow view (`view`): the depth of its
//! middle pixel is that of the first surface along the line, read back as a fraction of it (`fraction`)

use crate::view::camera::View;
use glam::{DVec3, DVec4};

/// Degrees across the view of a line of sight: its middle pixel some ten centimetres wide at 5 km
pub const ANGLE: f64 = 0.2;

/// The view from `from` looking at `to` (the local frame of `view`, `per_metre` its units per metre there): from a
/// tenth of a metre, or the line's two-thousandth, to past `to`. None for a line shorter than a centimetre
#[must_use]
pub fn view(view: &View, (from, to): (DVec3, DVec3), per_metre: f64) -> Option<View> {
    let line = to - from;
    let length = line.length();

    if length < 0.01 * per_metre {
        return None;
    }

    let forward = line / length;
    // Up the vertical, or north for a line straight up or down
    let up = if forward.z.abs() > 0.99 { DVec3::NEG_Y } else { DVec3::Z };
    let near = (0.1 * per_metre).max(length / 2000.0).min(length / 2.0);
    let far = length * 1.02 + per_metre;

    Some(view.looking((from, forward, up), (ANGLE.to_radians(), 1.0), (near, far)))
}

/// The fraction of the line from `from` to `to` before the surface at `depth` (0 to 1, WebGL's depth of `sight`) seen at
/// the middle of `sight`
#[must_use]
pub fn fraction(sight: &View, (from, to): (DVec3, DVec3), depth: f64) -> f64 {
    let p = sight.inverse * DVec4::new(0.0, 0.0, 2.0 * depth - 1.0, 1.0);

    (p.truncate() / p.w - from).length() / (to - from).length()
}

/// Whether the end of a line `metres` long is seen with its first surface at `fraction` of it: that surface at the end
/// itself (a point on the ground, on a roof, a summit the line grazes up to), a metre and three thousandths of the
/// line short of it at most (the relief's and the depth's precision)
#[must_use]
pub fn sees(fraction: f64, metres: f64) -> bool {
    fraction >= 1.0 - (1.0 + 0.003 * metres) / metres.max(1e-9)
}

#[cfg(test)]
mod tests;
