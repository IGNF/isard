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
    let projection = glam::dcamera::rh::proj::opengl::perspective(ANGLE.to_radians(), 1.0, near, far);
    let mut sight = view.clone();

    sight.view_proj = projection * glam::dcamera::rh::view::look_to_mat4(from, forward, up);
    sight.inverse = sight.view_proj.inverse();
    sight.eye = from;
    sight.near = near;
    sight.far = far;

    Some(sight)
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
mod tests {
    use super::*;

    #[test]
    fn the_middle_pixel_sees_along_the_line() {
        let view = crate::view::camera::Camera::new(0.0, 0.0, 17.0).view();
        let (from, to) = (DVec3::new(0.0, 0.0, 2.0), DVec3::new(300.0, 400.0, 2.0));
        let sight = super::view(&view, (from, to), 1.0).expect("a line");
        let project = |q: DVec3| {
            let c = sight.view_proj * q.extend(1.0);

            c.truncate() / c.w
        };

        // A point along the line: the middle of the view, its depth giving back its fraction
        let at = project(from.lerp(to, 0.4));

        assert!(at.x.abs() < 1e-9 && at.y.abs() < 1e-9);
        assert!((fraction(&sight, (from, to), f64::midpoint(at.z, 1.0)) - 0.4).abs() < 1e-6);
        // The end within the far plane, a point beside the line out of the view
        assert!(project(to).z < 1.0);
        assert!(project(from.lerp(to, 0.5) + DVec3::Z * 10.0).y > 1.0);
        // Straight up: a view still
        assert!(super::view(&view, (from, from + DVec3::Z * 50.0), 1.0).is_some());
        assert!(super::view(&view, (from, from), 1.0).is_none());
    }

    #[test]
    fn an_end_on_a_surface_is_seen() {
        // Nothing in the way, the end on the ground, a summit grazed three metres short of it on a kilometre; a hill ten metres short
        assert!(sees(f64::INFINITY, 1000.0) && sees(0.997, 1000.0));
        assert!(!sees(0.99, 1000.0));
    }
}
