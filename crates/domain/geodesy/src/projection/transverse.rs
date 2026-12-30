//! The transverse Mercator projection (EPSG method 9807: the UTM zones, the French overseas territories' grids) on any
//! ellipsoid, by Krüger's series to the sixth order of the third flattening (Karney, "Transverse Mercator with an
//! accuracy of a few nanometers", Journal of Geodesy 85, 2011): under 5 nm of error within 3900 km of the central
//! meridian, on WGS 84's ellipsoid. Not to be used past some 75° of longitude from it: it diverges at 90° on the
//! equator.
//!
//! The projection is conformal: a function of one complex variable, the isometric coordinate ζ = ψ + i λ (the
//! isometric latitude, which Mercator's y measures, and the longitude, its x). A flat view sums its power series
//! around its center from it (`isard_map::camera::TransverseFrame`).

use super::Complex;
use super::ellipsoid::{Ellipsoid, asinh, hypot, sin_cos, wrap};
use glam::DVec2;

/// The step of the derivative the convergence and the scale are read from (of the isometric coordinate)
const DERIVATIVE_STEP: f64 = 1e-6;

/// A transverse Mercator projection
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transverse {
    ellipsoid: Ellipsoid,
    /// Central meridian (radians)
    lon0: f64,
    /// False easting and northing (metres)
    x0: f64,
    y0: f64,
    /// k0 times the rectifying radius (metres), Krüger's coefficients from the conformal sphere to the projection (α)
    /// and back (β)
    ka: f64,
    alpha: [f64; 6],
    beta: [f64; 6],
}

/// ξ′ + i η′ moved by the series of `coefficients` c, times `sign` (1 for α, -1 for β, whose terms are subtracted):
/// ξ′ + Σ cⱼ sin(2jξ′) cosh(2jη′), η′ + Σ cⱼ cos(2jξ′) sinh(2jη′), that is ζ + Σ cⱼ sin(2jζ) of ζ = ξ′ + i η′. Summed
/// by Clenshaw's recurrence (as `GeographicLib` and PROJ do), from sin 2ζ and cos 2ζ alone: bⱼ = 2 cos 2ζ bⱼ₊₁ − bⱼ₊₂ +
/// cⱼ, the sum b₁ sin 2ζ. One sine, cosine and exponential for the six terms, in place of six of each
fn series(xi: f64, eta: f64, coefficients: &[f64; 6], sign: f64) -> (f64, f64) {
    let (sin_xi, cos_xi) = sin_cos(2.0 * xi);
    let exp_eta = (2.0 * eta).exp();
    let (sinh_eta, cosh_eta) = (0.5 * (exp_eta - 1.0 / exp_eta), f64::midpoint(exp_eta, 1.0 / exp_eta));
    let sine = Complex::new(sin_xi * cosh_eta, cos_xi * sinh_eta);
    let twice_cosine = Complex::new(cos_xi * cosh_eta, -sin_xi * sinh_eta).scale(2.0);
    let zero = Complex::new(0.0, 0.0);
    let (b1, _) = coefficients.iter().rev().fold((zero, zero), |(b1, b2), &coefficient| {
        (twice_cosine * b1 - b2 + Complex::new(sign * coefficient, 0.0), b1)
    });
    let sum = b1 * sine;

    (xi + sum.0.x, eta + sum.0.y)
}

impl Transverse {
    /// A projection of central meridian `lon0` (degrees), scale `k0` on it, false easting and northing `x0`, `y0`
    #[must_use]
    pub fn new(ellipsoid: Ellipsoid, lon0: f64, k0: f64, (x0, y0): (f64, f64)) -> Self {
        let n = ellipsoid.f / (2.0 - ellipsoid.f);
        let [n2, n3, n4, n5, n6] = [n.powi(2), n.powi(3), n.powi(4), n.powi(5), n.powi(6)];

        Self {
            ellipsoid,
            lon0: lon0.to_radians(),
            x0,
            y0,
            ka: k0 * ellipsoid.a * (1.0 + n2 / 4.0 + n4 / 64.0 + n6 / 256.0) / (1.0 + n),
            alpha: [
                n / 2.0 - 2.0 * n2 / 3.0 + 5.0 * n3 / 16.0 + 41.0 * n4 / 180.0 - 127.0 * n5 / 288.0
                    + 7891.0 * n6 / 37_800.0,
                13.0 * n2 / 48.0 - 3.0 * n3 / 5.0 + 557.0 * n4 / 1440.0 + 281.0 * n5 / 630.0
                    - 1_983_433.0 * n6 / 1_935_360.0,
                61.0 * n3 / 240.0 - 103.0 * n4 / 140.0 + 15_061.0 * n5 / 26_880.0 + 167_603.0 * n6 / 181_440.0,
                49_561.0 * n4 / 161_280.0 - 179.0 * n5 / 168.0 + 6_601_661.0 * n6 / 7_257_600.0,
                34_729.0 * n5 / 80_640.0 - 3_418_889.0 * n6 / 1_995_840.0,
                212_378_941.0 * n6 / 319_334_400.0,
            ],
            beta: [
                n / 2.0 - 2.0 * n2 / 3.0 + 37.0 * n3 / 96.0 - n4 / 360.0 - 81.0 * n5 / 512.0
                    + 96_199.0 * n6 / 604_800.0,
                n2 / 48.0 + n3 / 15.0 - 437.0 * n4 / 1440.0 + 46.0 * n5 / 105.0 - 1_118_711.0 * n6 / 3_870_720.0,
                17.0 * n3 / 480.0 - 37.0 * n4 / 840.0 - 209.0 * n5 / 4480.0 + 5569.0 * n6 / 90_720.0,
                4397.0 * n4 / 161_280.0 - 11.0 * n5 / 504.0 - 830_251.0 * n6 / 7_257_600.0,
                4583.0 * n5 / 161_280.0 - 108_847.0 * n6 / 3_991_680.0,
                20_648_693.0 * n6 / 638_668_800.0,
            ],
        }
    }

    /// UTM zone `zone` (1 to 60), north or south, on an ellipsoid
    #[must_use]
    pub fn utm(ellipsoid: Ellipsoid, zone: u32, south: bool) -> Self {
        let (lon0, k0, false_origin) = Self::utm_parameters(zone, south);

        Self::new(ellipsoid, lon0, k0, false_origin)
    }

    /// The false northing from the equator of a projection whose origin is at latitude `lat0` (degrees), with the false
    /// northing `y0` there: the same projection, its origin moved down its central meridian (Ireland's EPSG:2157,
    /// Portugal's EPSG:3763)
    pub(crate) fn northing_from_equator(ellipsoid: Ellipsoid, lat0: f64, k0: f64, y0: f64) -> f64 {
        if lat0 == 0.0 {
            return y0;
        }

        y0 - Self::new(ellipsoid, 0.0, k0, (0.0, 0.0)).forward(0.0, lat0).y
    }

    /// A UTM zone's central meridian (degrees), scale on it and false easting and northing (metres)
    #[must_use]
    pub(crate) fn utm_parameters(zone: u32, south: bool) -> (f64, f64, (f64, f64)) {
        (
            f64::from(zone) * 6.0 - 183.0,
            0.9996,
            (500_000.0, if south { 10_000_000.0 } else { 0.0 }),
        )
    }

    /// The projection of an EPSG code: the UTM zones of WGS 84 (32601 to 32660 north, 32701 to 32760 south), of ETRS89
    /// on GRS 80 (25828 to 25838), and the French overseas territories' grids on GRS 80: the Antilles (RGAF09, 5490:
    /// UTM 20 N), French Guiana (RGFG95, 2972: 22 N), Réunion (RGR92, 2975: 40 S), Mayotte (RGM04, 4471: 38 S), Saint
    /// Pierre and Miquelon (RGSPM06, 4467: 21 N); None for another
    #[must_use]
    pub fn from_epsg(code: u32) -> Option<Self> {
        let (grs80, wgs84) = (Ellipsoid::GRS80, Ellipsoid::WGS84);

        match code {
            32601..=32660 => Some(Self::utm(wgs84, code - 32600, false)),
            32701..=32760 => Some(Self::utm(wgs84, code - 32700, true)),
            25828..=25838 => Some(Self::utm(grs80, code - 25800, false)),
            5490 => Some(Self::utm(grs80, 20, false)),
            2972 => Some(Self::utm(grs80, 22, false)),
            2975 => Some(Self::utm(grs80, 40, true)),
            4471 => Some(Self::utm(grs80, 38, true)),
            4467 => Some(Self::utm(grs80, 21, false)),
            _ => None,
        }
    }

    /// Its ellipsoid
    #[must_use]
    pub fn ellipsoid(&self) -> Ellipsoid {
        self.ellipsoid
    }

    /// Central meridian (radians)
    #[must_use]
    pub fn central_meridian(&self) -> f64 {
        self.lon0
    }

    /// The isometric coordinate of a longitude and latitude (degrees) against the central meridian: ψ + i (λ − λ₀),
    /// the longitude taken within half a turn of it
    #[must_use]
    pub fn isometric(&self, lon: f64, lat: f64) -> Complex {
        Complex::new(
            self.ellipsoid.isometric(lat.to_radians()),
            wrap(lon.to_radians() - self.lon0),
        )
    }

    /// Northing and easting (metres, without the false ones) of an isometric coordinate: northing + i easting. The
    /// conformal sphere's ξ′ = atan2(sinh ψ, cos λ), η′ = asinh(sin λ / hypot(sinh ψ, cos λ)), then Krüger's α
    #[must_use]
    pub fn plane(&self, zeta: Complex) -> Complex {
        let (t, (sin, cos)) = (zeta.0.x.sinh(), sin_cos(zeta.0.y));
        let (xi, eta) = series(t.atan2(cos), asinh(sin / hypot(t, cos)), &self.alpha, 1.0);

        Complex::new(xi, eta).scale(self.ka)
    }

    /// Easting and northing (metres) of a longitude and latitude (degrees)
    #[must_use]
    pub fn forward(&self, lon: f64, lat: f64) -> DVec2 {
        let w = self.plane(self.isometric(lon, lat));

        DVec2::new(self.x0 + w.0.y, self.y0 + w.0.x)
    }

    /// Longitude and latitude (degrees) of an easting and northing (metres); the longitude within half a turn of the
    /// central meridian: past ±180° across the antimeridian (zone 60's east, zone 1's west)
    #[must_use]
    pub fn inverse(&self, p: DVec2) -> DVec2 {
        let (xi, eta) = series((p.y - self.y0) / self.ka, (p.x - self.x0) / self.ka, &self.beta, -1.0);
        let (sinh, (sin, cos)) = (eta.sinh(), sin_cos(xi));
        let psi = asinh(sin / hypot(sinh, cos));

        DVec2::new(
            (self.lon0 + sinh.atan2(cos)).to_degrees(),
            self.ellipsoid.from_isometric(psi).to_degrees(),
        )
    }

    /// The meridians' convergence at a longitude and latitude (degrees in; radians out, the grid's north clockwise
    /// from the true north), and the scale factor there (the plane's metres per metre of the ground): from the
    /// derivative of northing + i easting along ψ (the north), its angle and its length over the parallel's radius
    #[must_use]
    pub fn convergence_and_scale(&self, lon: f64, lat: f64) -> (f64, f64) {
        let zeta = self.isometric(lon, lat);
        let step = Complex::new(DERIVATIVE_STEP, 0.0);
        let d = (self.plane(zeta + step) - self.plane(zeta - step)).scale(0.5 / DERIVATIVE_STEP);

        (
            (-d.0.y).atan2(d.0.x),
            d.0.length() / self.ellipsoid.parallel_radius(lat.to_radians()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projection::Ellipsoid;

    #[test]
    fn utm_forward_and_back() {
        // Against PROJ: `tests/proj.rs`. Here Pointe-à-Pitre (UTM 20 N), Saint-Denis of Réunion (40 S), a zone's
        // edges, back to themselves
        for (code, lon, lat) in [
            (32620, -61.5333, 16.2411),
            (5490, -60.0, 18.0),
            (32740, 55.4504, -20.8789),
            (2975, 54.0, -21.0),
        ] {
            let tm = Transverse::from_epsg(code).unwrap();
            let back = tm.inverse(tm.forward(lon, lat));

            assert!((back - DVec2::new(lon, lat)).length() < 1e-9, "{code} {back}");
        }
        assert!(Transverse::from_epsg(2154).is_none());
    }

    #[test]
    fn its_convergence_and_scale() {
        let tm = Transverse::utm(Ellipsoid::GRS80, 20, false);
        // On the central meridian the grid's north is the north, the scale k0; east of it, the grid's north turned
        // clockwise (the meridians converge towards the pole), the scale larger
        let (on, k) = tm.convergence_and_scale(-63.0, 16.0);

        assert!(on.abs() < 1e-9 && (k - 0.9996).abs() < 1e-6, "{on} {k}");

        let (east, k) = tm.convergence_and_scale(-61.0, 16.0);

        assert!(east > 0.0 && k > 0.9996, "{east} {k}");
    }
}
