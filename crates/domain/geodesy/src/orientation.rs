//! A vehicle's attitude (a mobile mapping system's: Stereopolis), as iTowns reads it: heading, pitch and roll in
//! degrees, the frame Ry(−roll) · Rx(−pitch) · Rz(−heading) to east, north, up (`quaternionFromRollPitchHeading`).
//! Given in a projected CRS's grid, its heading counts from the grid's north; `true_north` turns it by the meridians'
//! convergence, as a panorama set's orientations are read (`isard_layers::imagery::read`).

use glam::DMat3;

/// Heading, pitch and roll (degrees)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attitude {
    /// Clockwise from the north
    pub heading: f64,
    /// As iTowns' files give it (`rotation`)
    pub pitch: f64,
    /// As iTowns' files give it (`rotation`)
    pub roll: f64,
}

impl Attitude {
    /// The matrix iTowns makes of these angles: Ry(−roll) · Rx(−pitch) · Rz(−heading), kept the same so that its
    /// panorama sets show the same. For a level vehicle it takes the vehicle's frame (x right, y ahead, z up) to east,
    /// north, up; the pitch and the roll turn about the east and north axes, not about the vehicle's own
    #[must_use]
    pub fn rotation(&self) -> DMat3 {
        DMat3::from_rotation_y(-self.roll.to_radians())
            * DMat3::from_rotation_x(-self.pitch.to_radians())
            * DMat3::from_rotation_z(-self.heading.to_radians())
    }

    /// The attitude of a rotation made as `rotation` makes it. With M = Ry(a) · Rx(b) · Rz(c): M₁₂ = −sin b,
    /// M₁₀ / M₁₁ = tan c, M₀₂ / M₂₂ = tan a (rows, columns)
    #[must_use]
    pub(crate) fn from_rotation(m: DMat3) -> Self {
        let at = |row: usize, column: usize| m.col(column)[row];

        Self {
            heading: -at(1, 0).atan2(at(1, 1)).to_degrees(),
            pitch: at(1, 2).clamp(-1.0, 1.0).asin().to_degrees(),
            roll: -at(0, 2).atan2(at(2, 2)).to_degrees(),
        }
    }

    /// The attitude against the true north of one given in a grid whose north is `convergence` (radians) clockwise
    /// from the true north there: its frame turned by Rz(−convergence)
    #[must_use]
    pub fn true_north(&self, convergence: f64) -> Self {
        Self::from_rotation(DMat3::from_rotation_z(-convergence) * self.rotation())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_near(a: Attitude, b: Attitude) {
        let turn = |d: f64| d - 360.0 * (d / 360.0).round();

        assert!(
            turn(a.heading - b.heading).abs() < 1e-9
                && (a.pitch - b.pitch).abs() < 1e-9
                && turn(a.roll - b.roll).abs() < 1e-9,
            "{a:?} {b:?}"
        );
    }

    #[test]
    fn an_attitude_from_its_rotation() {
        for attitude in [
            Attitude {
                heading: 0.0,
                pitch: 0.0,
                roll: 0.0,
            },
            Attitude {
                heading: 123.4,
                pitch: 2.5,
                roll: -1.25,
            },
            Attitude {
                heading: -170.0,
                pitch: -30.0,
                roll: 60.0,
            },
        ] {
            assert_near(Attitude::from_rotation(attitude.rotation()), attitude);
        }
    }

    #[test]
    fn level_the_heading_turns_by_the_convergence() {
        // The grid's north 1.5° clockwise from the true north: a heading of 90° in the grid is 91.5° from the true
        // north
        let level = Attitude {
            heading: 90.0,
            pitch: 0.0,
            roll: 0.0,
        };

        assert_near(
            level.true_north(1.5f64.to_radians()),
            Attitude { heading: 91.5, ..level },
        );
    }

    #[test]
    fn tilted_the_frame_turns_whole() {
        // Pitch and roll: the frame turned about the up axis, as the SDK's panoramas turn it on the fly
        let attitude = Attitude {
            heading: 30.0,
            pitch: 4.0,
            roll: -3.0,
        };
        let gamma = (-2.0f64).to_radians();
        let turned = attitude.true_north(gamma);
        let expected = DMat3::from_rotation_z(-gamma) * attitude.rotation();

        assert!(turned.rotation().abs_diff_eq(expected, 1e-12));
        assert!((turned.heading - 28.0).abs() < 0.2, "{turned:?}");
    }
}
