//! The eye kept above the ground (`GeoMapOptions.collisions`): a camera orbiting a point tilted towards a hill
//! between it and that point, or zoomed in close on a slope, would see the inside of the relief.

use super::Camera;
use glam::DVec2;

/// Halvings of the pitch between one that clears the ground and one that does not
const PITCH_BISECTIONS: usize = 16;
/// Zooms out at most, straight down, each from what the eye still lacks
const ZOOM_STEPS: usize = 4;

impl Camera {
    /// Metres the eye lacks to stand `clearance` metres above the ground under it (never closer to it than the near
    /// plane, which would cut it), negative when it stands higher; None where `ground` knows nothing under it
    fn clearance_lack(&self, clearance: f64, ground: &impl Fn(DVec2) -> Option<f64>) -> Option<f64> {
        let view = self.view();
        let (under, altitude) = Self::stand(&view, view.eye);
        let margin = clearance.max(view.near / view.vertical);

        Some(ground(under)? + margin - altitude)
    }

    /// Keeps the eye of a camera orbiting its center `clearance` metres above the ground (`ground`: its altitude at a
    /// Mercator point, metres, exaggeration included; None where it is not known). Tilted, the pitch is lowered until
    /// the eye clears it, the center, zoom and bearing kept (as Cesium does for a camera locked on a target);
    /// straight down and still under it, the camera zooms out. A street-level eye stands above its center already
    /// (`settle_elevation`). Returns whether the camera moved
    pub fn keep_eye_above(&mut self, clearance: f64, ground: impl Fn(DVec2) -> Option<f64>) -> bool {
        if self.first_person.is_some() || !clearance.is_finite() {
            return false;
        }

        match self.clearance_lack(clearance, &ground) {
            Some(lack) if lack > 0.0 => {}
            _ => return false,
        }

        let tilted = self.pitch;

        self.pitch = 0.0;

        if self.clearance_lack(clearance, &ground).is_some_and(|lack| lack > 0.0) {
            // Straight down over the center: the eye up by what it lacks, the zoom from the distance (again, as the
            // near plane goes back with it)
            for _ in 0..ZOOM_STEPS {
                let Some(lack) = self.clearance_lack(clearance, &ground).filter(|&lack| lack > 0.0) else {
                    break;
                };
                let view = self.view();
                let distance = view.center_distance / view.vertical;

                self.zoom -= ((distance + lack) / distance).log2();
                self.clamp();
            }
        } else {
            // Between a pitch that clears the ground and one that does not
            let (mut clear, mut under) = (0.0, tilted);

            for _ in 0..PITCH_BISECTIONS {
                self.pitch = f64::midpoint(clear, under);

                if self.clearance_lack(clearance, &ground).is_some_and(|lack| lack > 0.0) {
                    under = self.pitch;
                } else {
                    clear = self.pitch;
                }
            }
            self.pitch = clear;
        }

        true
    }
}
