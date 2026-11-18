//! A vehicle's attitude (a mobile mapping system's: Stereopolis), as iTowns reads it: heading, pitch and roll in
//! degrees, the frame Ry(−roll) · Rx(−pitch) · Rz(−heading) to east, north, up (`quaternionFromRollPitchHeading`).
//! Given in a projected CRS's grid, its heading counts from the grid's north; `true_north` turns it by the meridians'
//! convergence, as the SDK's panoramas do on the fly (`panoramaRotation`).

use glam::DMat3;

/// Heading, pitch and roll (degrees)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attitude {
    /// Clockwise from the north
    pub heading: f64,
    /// Nose up
    pub pitch: f64,
    /// Right side down
    pub roll: f64,
}

impl Attitude {
    /// The vehicle's frame to east, north, up: Ry(−roll) · Rx(−pitch) · Rz(−heading)
    #[must_use]
    pub fn rotation(&self) -> DMat3 {
        DMat3::from_rotation_y(-self.roll.to_radians())
            * DMat3::from_rotation_x(-self.pitch.to_radians())
            * DMat3::from_rotation_z(-self.heading.to_radians())
    }

    /// The attitude of a rotation made as `rotation` makes it. With M = Ry(a) · Rx(b) · Rz(c): M₁₂ = −sin b,
    /// M₁₀ / M₁₁ = tan c, M₀₂ / M₂₂ = tan a (rows, columns)
    #[must_use]
    pub fn from_rotation(m: DMat3) -> Self {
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
mod tests;
