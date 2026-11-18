//! An ellipsoid of revolution, as the projections take it, and its conformal latitude: the isometric latitude ψ and
//! τ′ = sinh ψ, and back (Karney's Newton steps, 2011: two or three, to the last bit).

use std::f64::consts::PI;

/// An ellipsoid: its semi-major axis (metres) and flattening
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ellipsoid {
    /// Semi-major axis (metres)
    pub a: f64,
    /// Flattening
    pub f: f64,
    /// First eccentricity
    pub e: f64,
}

impl Ellipsoid {
    /// GRS 80, the ellipsoid of RGF93 and ETRS89 (Lambert-93's, the CC zones', the ETRS89 and overseas UTM zones')
    pub const GRS80: Self = Self::new(6_378_137.0, 1.0 / 298.257_222_101);
    /// WGS 84 (the UTM zones of WGS 84, the polar stereographic grids)
    pub const WGS84: Self = Self::new(6_378_137.0, 1.0 / 298.257_223_563);

    /// Of a semi-major axis (metres) and a flattening (0: a sphere)
    #[must_use]
    pub const fn new(a: f64, f: f64) -> Self {
        Self {
            a,
            f,
            e: const_sqrt(f * (2.0 - f)),
        }
    }

    /// e atanh(e x): the eccentricity's part of the isometric latitude at sin φ = x
    #[must_use]
    pub fn eatanhe(&self, x: f64) -> f64 {
        self.e * (self.e * x).atanh()
    }

    /// The isometric latitude (unitless) of a latitude (radians): asinh(tan φ) − e atanh(e sin φ) (the sphere's
    /// asinh(tan φ) = atanh(sin φ), exact near the poles)
    #[must_use]
    pub fn isometric(&self, lat: f64) -> f64 {
        lat.tan().asinh() - self.eatanhe(lat.sin())
    }

    /// The eccentricity's part of the isometric latitude of a latitude (radians): `isometric` is the sphere's less this
    #[must_use]
    pub fn eccentric(&self, lat: f64) -> f64 {
        self.eatanhe(lat.sin())
    }

    /// τ′ = sinh ψ of τ = tan φ
    fn taupf(&self, tau: f64) -> f64 {
        let tau1 = tau.hypot(1.0);
        let sig = self.eatanhe(tau / tau1).sinh();

        sig.hypot(1.0) * tau - sig * tau1
    }

    /// The latitude (radians) of an isometric latitude: τ from τ′ = sinh ψ by Newton's method (Karney, 2011)
    #[must_use]
    pub fn from_isometric(&self, psi: f64) -> f64 {
        let taup = psi.sinh();

        if !taup.is_finite() {
            return (PI / 2.0).copysign(psi);
        }

        let e2m = 1.0 - self.e * self.e;
        let mut tau = if taup.abs() > 70.0 {
            taup * self.eatanhe(1.0).exp()
        } else {
            taup / e2m
        };

        for _ in 0..5 {
            let taupa = self.taupf(tau);
            let dtau = (taup - taupa) * (1.0 + e2m * tau * tau) / (e2m * tau.hypot(1.0) * taupa.hypot(1.0));

            tau += dtau;
            if dtau.abs() < 1e-15 * tau.abs().max(1.0) {
                break;
            }
        }

        tau.atan()
    }

    /// The radius of the parallel of a latitude (radians): the ground's metres per radian of longitude, and per unit of
    /// isometric latitude
    #[must_use]
    pub fn parallel_radius(&self, lat: f64) -> f64 {
        self.a * lat.cos() / (1.0 - (self.e * lat.sin()).powi(2)).sqrt()
    }
}

/// √x, in a constant: Newton's steps from x (for an eccentricity squared, under 1)
const fn const_sqrt(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }

    let mut r = if x < 1.0 { 1.0 } else { x };
    let mut i = 0;

    while i < 64 {
        r = f64::midpoint(r, x / r);
        i += 1;
    }

    r
}

/// An angle (radians) brought into [−π, π]
#[must_use]
pub fn wrap(angle: f64) -> f64 {
    angle - 2.0 * PI * (angle / (2.0 * PI)).round()
}

#[cfg(test)]
mod tests;
