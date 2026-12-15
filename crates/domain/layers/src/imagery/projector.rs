//! Projectors: a camera's image (a video, a photo) thrown onto the scene from where the camera stood, as it saw it.
//! What the page sets (the camera's place, its heading, tilt and roll, its angles of view, its range), and the view
//! from it in the local frame of the camera's view: the engines draw the solid scene's depth from there and lay the
//! image over the pixels that view sees

use glam::{DQuat, DVec2, DVec3};
use isard_map::camera::View;
use isard_map::camera::observer::{Cone, Eye, Observer};

/// Numbers a projector takes from the page
pub const NUMBERS: usize = 10;

/// A camera an image is thrown from, as the page gives it (the SDK's `ProjectorCamera`): what it leaves out takes the
/// projector's defaults
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProjectorCamera {
    /// Longitude, latitude (degrees)
    pub position: [f64; 2],
    /// Metres above the ground (default 10), or above sea level
    pub height: Option<f64>,
    /// Whether `height` is above sea level (an aircraft's altitude), not above the ground under it
    pub above_sea: bool,
    /// Metres it throws the image to (default 500)
    pub range: Option<f64>,
    /// Degrees clockwise from north it looks (default 0)
    pub direction: Option<f64>,
    /// Degrees above the horizon it looks, negative below (default 0)
    pub tilt: Option<f64>,
    /// Degrees about its axis, its right side down (default 0)
    pub roll: Option<f64>,
    /// Angle of view across, degrees (default 60)
    pub fov: Option<f64>,
    /// Angle of view up and down, degrees (default: from `fov` and the image's width and height)
    pub vertical_fov: Option<f64>,
}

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
        let view = isard_map::camera::Camera::new(0.0, 0.0, 12.0).view();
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
        let view = isard_map::camera::Camera::new(0.0, 0.0, 17.0).view();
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
}
