//! Projectors: a camera's image (a video, a photo) thrown onto the scene from where the camera stood, as it saw it.
//! What the page sets (the camera's place, its heading, tilt and roll, its angles of view, its range), and the view
//! from it in the local frame of the camera's view: the engines draw the solid scene's depth from there and lay the
//! image over the pixels that view sees

use crate::analysis::viewshed::{Cone, Eye, Observer};
use crate::view::camera::View;
use glam::{DQuat, DVec2, DVec3};

/// Numbers a projector takes from the page
pub const NUMBERS: usize = 10;

/// A camera an image is thrown from
#[derive(Clone, Copy, Debug)]
pub struct Projector {
    /// Where it stands (metres above the ground) and how far it throws
    pub observer: Observer,
    /// Where it looks, and its angles of view
    pub cone: Cone,
    /// Degrees about its axis, its right side down
    pub roll: f64,
    /// Whether its height is above sea level (an aircraft's altitude), not above the ground under it
    pub above_sea: bool,
}

impl Projector {
    /// From the page's `NUMBERS` numbers: longitude, latitude (degrees), metres above the ground, range (metres),
    /// heading (degrees clockwise from north), tilt (degrees above the horizon), roll (degrees, the right side down),
    /// angles of view across and up (degrees), 1 for a height above sea level
    #[must_use]
    pub fn new(numbers: &[f64]) -> Self {
        let at = |i: usize, default: f64| numbers.get(i).copied().filter(|v| v.is_finite()).unwrap_or(default);

        Self {
            observer: Observer {
                position: DVec2::new(at(0, 0.0), at(1, 0.0).clamp(-85.0, 85.0)),
                height: at(2, 10.0).clamp(0.0, 100_000.0),
                range: at(3, 500.0).clamp(1.0, 100_000.0),
                cone: None,
            },
            cone: Cone {
                heading: at(4, 0.0),
                tilt: at(5, 0.0).clamp(-90.0, 90.0),
                across: at(7, 60.0).clamp(1.0, 170.0),
                up: at(8, 40.0).clamp(1.0, 170.0),
            },
            roll: at(6, 0.0),
            above_sea: at(9, 0.0) > 0.5,
        }
    }

    /// Its axes in the local frame (x east, y south, z up), rolled: right, up, forward. Looking straight down, the
    /// heading still turns it (its up towards the heading)
    #[must_use]
    pub fn axes(&self) -> [DVec3; 3] {
        let [right, up, forward] = self.cone.axes();
        let roll = DQuat::from_axis_angle(forward, -self.roll.to_radians());

        [roll * right, roll * up, forward]
    }

    /// The view from it in the local frame of `view` (`eye` its eye there): the scene within its angles of view, from
    /// its near plane to its range. As the viewshed's faces, mirrored across (the local frame's y is south): its right
    /// at clip x = -1, the image's u is `0.5 - x / 2`
    #[must_use]
    pub fn view(&self, view: &View, eye: &Eye) -> View {
        let [_, up, forward] = self.axes();
        let (x, y) = self.cone.tangents();

        view.looking((eye.eye, forward, up), (2.0 * y.atan(), x / y), (eye.near, eye.far))
    }

    /// Its eye in the local frame of `view`, `ground` the relief's altitude under it (metres, 0 without; left out for a
    /// height above sea level)
    #[must_use]
    pub fn eye(&self, view: &View, ground: f64) -> Eye {
        self.observer.eye(view, if self.above_sea { 0.0 } else { ground })
    }
}

/// The `q` of a quad's corners (in order round it, in a plane): its texture coordinates multiplied by them, and divided
/// back per pixel, lay the image as the plane in perspective, not broken along the diagonal the quad is drawn with. Each
/// corner's distance to where the diagonals cross, over the opposite corner's, plus one; 1 for a corner of a quad with
/// no crossing (flat, or folded)
#[must_use]
pub fn projective(corners: [DVec3; 4]) -> [f64; 4] {
    let [a, b, c, d] = corners;
    // The diagonals a → c and b → d, where they come nearest
    let (u, v, w) = (c - a, d - b, a - b);
    let (uu, uv, vv, uw, vw) = (u.dot(u), u.dot(v), v.dot(v), u.dot(w), v.dot(w));
    let det = uu * vv - uv * uv;

    if det <= 1e-12 * uu * vv {
        return [1.0; 4];
    }

    let s = (uv * vw - vv * uw) / det;
    let t = (uu * vw - uv * uw) / det;

    if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
        return [1.0; 4];
    }

    let distance = [s, t, 1.0 - s, 1.0 - t];

    std::array::from_fn(|i| {
        let opposite = distance[(i + 2) % 4];

        if opposite > 1e-9 {
            (distance[i] + opposite) / opposite
        } else {
            1.0
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_their_defaults() {
        let p = Projector::new(&[2.0, 48.0, f64::NAN, 300.0, 90.0, -30.0]);

        assert!((p.observer.height - 10.0).abs() < 1e-12);
        assert!((p.observer.range - 300.0).abs() < 1e-12);
        assert!((p.cone.across - 60.0).abs() < 1e-12 && (p.cone.up - 40.0).abs() < 1e-12);
        assert!(p.roll.abs() < 1e-12);
        assert!(!p.above_sea);
    }

    #[test]
    fn a_height_above_sea_level_leaves_the_ground_out() {
        let view = crate::view::camera::Camera::new(0.0, 0.0, 12.0).view();
        let numbers = [0.0, 0.0, 1000.0, 5000.0, 0.0, -30.0, 0.0, 20.0, 10.0];
        let ground = Projector::new(&numbers).eye(&view, 400.0).eye;
        let sea = Projector::new(&[&numbers[..], &[1.0]].concat()).eye(&view, 400.0).eye;

        // Above the ground, 400 m higher than above sea level
        assert!(ground.z > sea.z);
        assert!(Projector::new(&[&numbers[..], &[1.0]].concat()).above_sea);
    }

    #[test]
    fn a_roll_turns_the_image_about_the_axis() {
        let mut p = Projector::new(&[0.0, 0.0, 10.0, 100.0, 90.0, 0.0, 0.0, 60.0, 40.0]);
        let [right, up, forward] = p.axes();

        // Looking east: the right south, the up up
        assert!((forward - DVec3::X).length() < 1e-9);
        assert!((right - DVec3::Y).length() < 1e-9 && (up - DVec3::Z).length() < 1e-9);
        // Its right side down by 90°: the right now down, the up south
        p.roll = 90.0;

        let [right, up, _] = p.axes();

        assert!((right - DVec3::NEG_Z).length() < 1e-9, "{right}");
        assert!((up - DVec3::Y).length() < 1e-9, "{up}");
    }

    #[test]
    fn its_view_sees_along_its_axis_within_its_angles() {
        let view = crate::view::camera::Camera::new(0.0, 0.0, 17.0).view();
        let p = Projector::new(&[0.0, 0.0, 10.0, 100.0, 90.0, 0.0, 0.0, 90.0, 60.0]);
        let eye = Eye {
            eye: DVec3::ZERO,
            per_metre: 1.0,
            range: 100.0,
            near: 0.5,
            far: 105.0,
        };
        let m = p.view(&view, &eye).view_proj;
        let at = |q: DVec3| {
            let c = m * q.extend(1.0);

            c.truncate() / c.w
        };

        // Straight ahead: the middle of the image, between its planes
        let ahead = at(DVec3::new(50.0, 0.0, 0.0));

        assert!(ahead.x.abs() < 1e-9 && ahead.y.abs() < 1e-9 && ahead.z > -1.0 && ahead.z < 1.0);
        // 45° to its right (south): the image's right edge (mirrored: x = -1); 30° up: its top edge
        assert!((at(DVec3::new(50.0, 50.0, 0.0)).x + 1.0).abs() < 1e-9);
        assert!((at(DVec3::new(50.0, 0.0, 50.0 * 30f64.to_radians().tan())).y - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_trapezoid_lays_its_image_in_perspective() {
        // A rectangle: the same q at each corner
        let rectangle = [DVec3::ZERO, DVec3::X * 2.0, DVec3::new(2.0, 1.0, 0.0), DVec3::Y];

        assert!(projective(rectangle).iter().all(|q| (q - 2.0).abs() < 1e-9));

        // A trapezoid, its top twice as long as its bottom (a rectangle seen at an angle): the middle of the image,
        // interpolated along a diagonal and divided by q, where the diagonals cross
        let trapezoid = [
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(4.0, 1.0, 0.0),
            DVec3::new(3.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
        ];
        let q = projective(trapezoid);
        let (uv0, uv2) = ([0.0, 0.0], [1.0, 1.0]);
        // The crossing is 2/3 of the way from corner 0 to corner 2
        let f = 2.0 / 3.0;
        let mixed = |i: usize| (uv0[i] * q[0] * (1.0 - f) + uv2[i] * q[2] * f) / (q[0] * (1.0 - f) + q[2] * f);

        assert!((mixed(0) - 0.5).abs() < 1e-9 && (mixed(1) - 0.5).abs() < 1e-9);
    }
}
