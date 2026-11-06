//! Viewshed: what can be seen from points. What the page sets (the observers, each within its range, all around or one
//! way only, and the look of the result), where an observer's eye stands in the local frame, the planes of its cube of
//! depths, and the segments of its cone's outline drawn in 3D. The engines draw the cube and compare with it

use crate::view::camera::View;
use glam::{DVec2, DVec3};

/// Observers at most
pub const OBSERVERS: usize = 16;
/// Steps of a cone's outline's arc at the range
const STEPS: usize = 24;

/// What the page set: the observers and the look of the result
#[derive(Clone, Debug)]
pub struct Settings {
    /// The points the view is taken from
    pub observers: Vec<Observer>,
    /// What some observer sees is tinted with this color (RGB 0-1)
    pub visible: [f32; 3],
    /// What is hidden from all those that reach it with this one (RGB 0-1)
    pub hidden: [f32; 3],
    /// The tint's opacity (0-1)
    pub opacity: f32,
    /// The color of the cones' edges drawn in 3D, if they are
    pub outline: Option<[f32; 3]>,
    /// A coverage at this altitude (metres, as the relief's altitudes) in place of the surfaces' tint: the plane at that
    /// altitude (the shell round the globe) tinted where the observers see it and where they reach it hidden (a
    /// radar's coverage of an aircraft flying there), left out under the relief
    pub altitude: Option<f64>,
}

impl Settings {
    /// From the page's numbers: 8 per observer (16 at most): longitude, latitude (degrees), metres above the ground,
    /// range (metres), then to look one way only heading, tilt, angles of view across and up (degrees), the heading
    /// NaN to look all around; the colors seen and hidden (RGB 0-1), the opacity, the outline's color (RGB 0-1, or
    /// empty)
    #[must_use]
    pub fn new(observers: &[f64], visible: &[f32], hidden: &[f32], opacity: f32, outline: &[f32]) -> Self {
        let rgb = |c: &[f32]| [0, 1, 2].map(|i| c.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0));
        let finite = |v: f64, default: f64| if v.is_finite() { v } else { default };
        let observers = observers
            .as_chunks::<8>()
            .0
            .iter()
            .take(OBSERVERS)
            .map(|o| Observer {
                position: DVec2::new(finite(o[0], 0.0), finite(o[1], 0.0).clamp(-85.0, 85.0)),
                height: finite(o[2], 1.7).clamp(0.0, 10_000.0),
                range: finite(o[3], 1000.0).clamp(1.0, 100_000.0),
                cone: o[4].is_finite().then(|| Cone {
                    heading: o[4],
                    tilt: finite(o[5], 0.0).clamp(-89.0, 89.0),
                    across: finite(o[6], 60.0).clamp(1.0, 179.0),
                    up: finite(o[7], 40.0).clamp(1.0, 179.0),
                }),
            })
            .collect();

        Self {
            observers,
            visible: rgb(visible),
            hidden: rgb(hidden),
            opacity: if opacity.is_finite() {
                opacity.clamp(0.0, 1.0)
            } else {
                0.5
            },
            outline: (outline.len() >= 3).then(|| rgb(outline)),
            altitude: None,
        }
    }
}

/// A point the view is taken from
#[derive(Clone, Copy, Debug)]
pub struct Observer {
    /// Longitude, latitude (degrees)
    pub position: DVec2,
    /// Metres above the ground
    pub height: f64,
    /// Metres around the observer
    pub range: f64,
    /// One way only, or all around
    pub cone: Option<Cone>,
}

/// An observer in the local frame of a view: its eye, the frame's units per metre there, its range and the near and
/// far planes of its cube (units of the local frame)
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    /// The observer's eye
    pub eye: DVec3,
    /// Units of the local frame per metre there
    pub per_metre: f64,
    /// The observer's range
    pub range: f64,
    /// The near plane of its cube
    pub near: f64,
    /// The far plane of its cube
    pub far: f64,
}

impl Observer {
    /// Its eye in the local frame of `view`, `ground` the relief's altitude under it (metres, 0 without)
    #[must_use]
    pub fn eye(&self, view: &View, ground: f64) -> Eye {
        let per_metre = view.pixels_per_metre(self.position.y);
        let range = self.range * per_metre;

        Eye {
            eye: view.geodetic(DVec3::new(self.position.x, self.position.y, ground + self.height)),
            per_metre,
            range,
            near: (0.2 * per_metre).max(range / 20_000.0),
            far: range * 1.05,
        }
    }
}

/// One way only: heading (degrees clockwise from north), tilt (degrees above the horizon), angles of view across and
/// up (degrees)
#[derive(Clone, Copy, Debug)]
pub struct Cone {
    /// Degrees clockwise from north
    pub heading: f64,
    /// Degrees above the horizon
    pub tilt: f64,
    /// The angle of view across (degrees)
    pub across: f64,
    /// The angle of view up (degrees)
    pub up: f64,
}

impl Cone {
    /// Its axes in the local frame (x east, y south, z up): right, up, forward
    #[must_use]
    pub fn axes(&self) -> [DVec3; 3] {
        let (heading, tilt) = (self.heading.to_radians(), self.tilt.to_radians());
        let forward = DVec3::new(heading.sin() * tilt.cos(), -heading.cos() * tilt.cos(), tilt.sin());
        let right = DVec3::new(heading.cos(), heading.sin(), 0.0);

        [right, forward.cross(right), forward]
    }

    /// Tangents of its half angles, across and up
    #[must_use]
    pub fn tangents(&self) -> (f64, f64) {
        (
            (self.across / 2.0).to_radians().tan(),
            (self.up / 2.0).to_radians().tan(),
        )
    }

    /// The segments of its fan from `eye`, `range` long (units of the local frame): its left and right edges and its
    /// axis, then the arc at the range between the edges. The whole pyramid of a wide vertical field of view would
    /// mostly stand in the sky and under the ground; the fan shows the direction, the width, the range, the height and
    /// the tilt
    pub fn outline(&self, eye: DVec3, range: f64, out: &mut Vec<[DVec3; 2]>) {
        let [right, _, forward] = self.axes();
        let (tx, _) = self.tangents();
        let at = |x: f64| eye + (right * x * tx + forward).normalize() * range;

        for x in [-1.0, 0.0, 1.0] {
            out.push([eye, at(x)]);
        }

        for step in 0..STEPS {
            let (s, t) = (step as f64 / STEPS as f64, (step + 1) as f64 / STEPS as f64);

            out.push([at(2.0 * s - 1.0), at(2.0 * t - 1.0)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observers_from_numbers() {
        let s = Settings::new(
            &[
                2.0,
                48.0,
                f64::NAN,
                500.0,
                90.0,
                10.0,
                60.0,
                40.0,
                3.0,
                47.0,
                2.0,
                100.0,
                f64::NAN,
                0.0,
                0.0,
                0.0,
            ],
            &[0.0, 1.0, 0.0],
            &[2.0],
            f32::NAN,
            &[],
        );

        assert_eq!(s.observers.len(), 2);
        assert!((s.observers[0].height - 1.7).abs() < 1e-12);
        assert!(s.observers[0].cone.is_some() && s.observers[1].cone.is_none());
        assert_eq!(s.hidden, [1.0, 0.0, 0.0]);
        assert!((s.opacity - 0.5).abs() < 1e-6 && s.outline.is_none());
    }

    #[test]
    fn a_cone_looks_along_its_heading() {
        let cone = Cone {
            heading: 90.0,
            tilt: 0.0,
            across: 90.0,
            up: 40.0,
        };
        let [right, up, forward] = cone.axes();

        // East, then the right is south (y), up is up
        assert!((forward - DVec3::X).length() < 1e-9);
        assert!((right - DVec3::Y).length() < 1e-9);
        assert!((up - DVec3::Z).length() < 1e-9 || (up + DVec3::Z).length() < 1e-9);
        assert!((cone.tangents().0 - 1.0).abs() < 1e-9);

        let mut segments = Vec::new();

        cone.outline(DVec3::ZERO, 10.0, &mut segments);
        assert_eq!(segments.len(), 3 + STEPS);
        assert!(segments.iter().flatten().all(|p| p.length() <= 10.0 + 1e-9));
    }
}
