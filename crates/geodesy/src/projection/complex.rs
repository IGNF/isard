//! Complex numbers, for the conformal projections: a function of one complex variable (the transverse Mercator's
//! plane, its power series round a view's center)

use glam::DVec2;
use std::ops::{Add, Div, Mul, Sub};

/// A complex number, its real part `x`, its imaginary part `y`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Complex(pub DVec2);

impl Add for Complex {
    type Output = Self;

    fn add(self, o: Self) -> Self {
        Self(self.0 + o.0)
    }
}

impl Sub for Complex {
    type Output = Self;

    fn sub(self, o: Self) -> Self {
        Self(self.0 - o.0)
    }
}

impl Mul for Complex {
    type Output = Self;

    fn mul(self, o: Self) -> Self {
        Self::new(self.0.x * o.0.x - self.0.y * o.0.y, self.0.x * o.0.y + self.0.y * o.0.x)
    }
}

impl Div for Complex {
    type Output = Self;

    fn div(self, o: Self) -> Self {
        let d = o.0.length_squared();

        Self::new(
            (self.0.x * o.0.x + self.0.y * o.0.y) / d,
            (self.0.y * o.0.x - self.0.x * o.0.y) / d,
        )
    }
}

impl Complex {
    /// re + i im
    #[must_use]
    pub const fn new(re: f64, im: f64) -> Self {
        Self(DVec2::new(re, im))
    }

    /// self × k, k real
    #[must_use]
    pub fn scale(self, k: f64) -> Self {
        Self(self.0 * k)
    }

    /// e^self
    #[must_use]
    pub fn exp(self) -> Self {
        let r = self.0.x.exp();

        Self::new(r * self.0.y.cos(), r * self.0.y.sin())
    }

    /// The principal logarithm
    #[must_use]
    pub fn ln(self) -> Self {
        Self::new(self.0.length().ln(), self.0.y.atan2(self.0.x))
    }

    /// sin(self)
    #[must_use]
    pub fn sin(self) -> Self {
        Self::new(self.0.x.sin() * self.0.y.cosh(), self.0.x.cos() * self.0.y.sinh())
    }

    /// e^(iθ)
    #[must_use]
    pub fn polar(theta: f64) -> Self {
        Self::new(theta.cos(), theta.sin())
    }
}
