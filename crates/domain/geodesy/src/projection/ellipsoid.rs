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

    /// Whether latitudes on it are WGS 84's: its axes less than a metre from WGS 84's, the accuracy to
    /// which isard takes a datum as WGS 84's (GRS 80, a rounded flattening, the GSK-2011's). On another ellipsoid the
    /// same place has another latitude, whatever the shift between the datums' centers: 91 m away at 45° on
    /// International 1924
    #[must_use]
    pub fn is_wgs84(&self) -> bool {
        let polar = |ellipsoid: &Self| ellipsoid.a * (1.0 - ellipsoid.f);

        (self.a - Self::WGS84.a).abs() < 1.0 && (polar(self) - polar(&Self::WGS84)).abs() < 1.0
    }

    /// e atanh(e x): the eccentricity's part of the isometric latitude at sin φ = x
    #[must_use]
    #[inline]
    pub(crate) fn eatanhe(&self, x: f64) -> f64 {
        let ex = self.e * x;

        if ex.abs() > 0.1 {
            return self.e * ex.atanh();
        }

        // atanh's series, Σ x^(2k+1) / (2k+1): its remainder past x^15 under 1e-17 of it for |x| ≤ 0.1 (the Earth's
        // e is 0.082), without the logarithm atanh takes
        let x2 = ex * ex;
        let sum = 1.0
            + x2 * (1.0 / 3.0
                + x2 * (1.0 / 5.0
                    + x2 * (1.0 / 7.0 + x2 * (1.0 / 9.0 + x2 * (1.0 / 11.0 + x2 * (1.0 / 13.0 + x2 * (1.0 / 15.0)))))));

        self.e * ex * sum
    }

    /// The isometric latitude (unitless) of a latitude (radians): atanh(sin φ) − e atanh(e sin φ), what the
    /// projections' forward mostly costs. One sine for both terms, the sphere's ½ ln((1 + s) / (1 − s)) while 1 − |s|
    /// keeps its digits (below 82°); nearer the poles, the equal asinh(tan φ), exact there
    #[must_use]
    #[inline]
    pub fn isometric(&self, lat: f64) -> f64 {
        let s = lat.sin();
        let sphere = if s.abs() < 0.99 {
            0.5 * ((1.0 + s) / (1.0 - s)).ln()
        } else {
            asinh(lat.tan())
        };

        sphere - self.eatanhe(s)
    }

    /// What the ellipsoid takes off the sphere's isometric latitude, e atanh(e sin φ), at a latitude (radians)
    #[must_use]
    pub fn isometric_correction(&self, lat: f64) -> f64 {
        self.eatanhe(lat.sin())
    }

    /// τ′ = sinh ψ, the tangent of the conformal latitude, of τ = tan φ (`GeographicLib`'s `taupf`)
    fn conformal_tangent(&self, tau: f64) -> f64 {
        let tau1 = hypot(tau, 1.0);
        let sig = self.eatanhe(tau / tau1).sinh();

        hypot(sig, 1.0) * tau - sig * tau1
    }

    /// The latitude (radians) of an isometric latitude: τ from τ′ = sinh ψ by Newton's method (Karney, 2011)
    #[must_use]
    pub fn from_isometric(&self, psi: f64) -> f64 {
        let taup = psi.sinh();

        if !taup.is_finite() {
            return (PI / 2.0).copysign(psi);
        }

        let e2m = 1.0 - self.e * self.e;
        // The start: near the poles τ′ comes close to τ e^(−e atanh e), near the equator to (1 − e²) τ
        let mut tau = if taup.abs() > POLAR_TANGENT {
            taup * self.eatanhe(1.0).exp()
        } else {
            taup / e2m
        };

        for _ in 0..5 {
            let taupa = self.conformal_tangent(tau);
            let dtau = (taup - taupa) * (1.0 + e2m * tau * tau) / (e2m * hypot(tau, 1.0) * hypot(taupa, 1.0));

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

/// The tangent past which a latitude is near a pole for `from_isometric`'s first guess (89.2°)
const POLAR_TANGENT: f64 = 70.0;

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

/// The sine and cosine of an angle (radians). With the feature `libm-sincos` on WebAssembly (the geodesy module,
/// `bindings/geodesy`), libm's `sincos`: one reduction of the angle for both, where `f64::sin_cos` takes two and is a
/// third slower; the SDK's points take this path one at a time. Elsewhere the platform's: the engine projects few
/// points a frame and spares libm's bytes
#[must_use]
#[inline]
pub fn sin_cos(x: f64) -> (f64, f64) {
    #[cfg(all(target_arch = "wasm32", feature = "libm-sincos"))]
    return libm::sincos(x);
    #[cfg(not(all(target_arch = "wasm32", feature = "libm-sincos")))]
    return x.sin_cos();
}

/// √(x² + y²), without `f64::hypot`'s scaling against overflow: the projections' values (metres, tangents short of
/// 1e150) are far from it, and on WebAssembly libm's `hypot` costs some ten sines (28 ns in Chromium)
#[must_use]
#[inline]
pub fn hypot(x: f64, y: f64) -> f64 {
    (x * x + y * y).sqrt()
}

/// asinh x as ln(1 + |x| + x² / (1 + √(1 + x²))), exact for a small x (`ln_1p`), without the `hypot` of `f64::asinh`
#[must_use]
#[inline]
pub fn asinh(x: f64) -> f64 {
    let a = x.abs();

    (a + a * a / (1.0 + hypot(a, 1.0))).ln_1p().copysign(x)
}

/// An angle (radians) brought into [−π, π]
#[must_use]
#[inline]
pub fn wrap(angle: f64) -> f64 {
    angle - 2.0 * PI * (angle / (2.0 * PI)).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ellipsoids() {
        // GRS 80's first eccentricity, as the IGN gives it
        assert!((Ellipsoid::GRS80.e - 0.081_819_191_042_815_8).abs() < 1e-16);
        assert!((Ellipsoid::WGS84.e - 0.081_819_190_842_621_5).abs() < 1e-16);
        assert_eq!(Ellipsoid::new(6_371_000.0, 0.0).e.to_bits(), 0);
    }

    #[test]
    fn isometric_and_back() {
        for ellipsoid in [
            Ellipsoid::GRS80,
            Ellipsoid::WGS84,
            Ellipsoid::new(6_378_388.0, 1.0 / 297.0),
        ] {
            for deg in [-89.999, -60.0, -12.5, 0.0, 1e-9, 33.3, 46.5, 80.0, 89.9999] {
                let lat = f64::to_radians(deg);
                let back = ellipsoid.from_isometric(ellipsoid.isometric(lat));

                assert!((back - lat).abs() < 1e-14, "{deg}: {}", back.to_degrees());
            }
        }
        assert_eq!(Ellipsoid::GRS80.from_isometric(f64::INFINITY), PI / 2.0);
        assert_eq!(Ellipsoid::GRS80.from_isometric(-1e4), -PI / 2.0);
    }

    #[test]
    fn angles_wrapped() {
        assert!((wrap(3.0 * PI / 2.0) + PI / 2.0).abs() < 1e-15);
        assert!((wrap(-0.25) + 0.25).abs() < 1e-15);
    }
}
