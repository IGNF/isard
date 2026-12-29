//! Lambert's conformal conic projection (EPSG method 9802, two standard parallels: Lambert-93, the CC zones; 9801, one)
//! and its limit at a pole, the polar stereographic one (9829 of a standard parallel, 9810 of a scale at the pole), on
//! any ellipsoid.
//!
//! On the sphere, ρ = ρ₀ e^(−n ψ) and θ = n (λ − λ₀), ψ the isometric latitude (which Mercator's y measures) and λ the
//! longitude (its x); on the ellipsoid, ψ less the term of its eccentricity (`e atanh(e sin φ)`), small and smooth.
//! The meridians' convergence is θ itself, the scale ρ n over the parallel's radius.

use super::ellipsoid::{Ellipsoid, hypot, sin_cos, wrap};
use glam::DVec2;

/// A Lambert conformal conic projection, or a polar stereographic one
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conic {
    ellipsoid: Ellipsoid,
    /// The cone's constant (±1: polar)
    n: f64,
    /// ρ at the isometric latitude 0 (metres): ρ = c e^(−n ψ)
    c: f64,
    /// ρ at the latitude of origin, the false easting and northing (metres)
    rho0: f64,
    x0: f64,
    y0: f64,
    /// Central meridian (radians)
    lon0: f64,
    /// The latitude `reference_latitude` gives (radians)
    lat0: f64,
}

impl Conic {
    /// Whether two standard parallels (degrees) make a cone, as PROJ checks: neither at a pole, and not opposite (both
    /// on the equator, `lat1 = -lat2`), where the cone is a cylinder and n is 0
    #[must_use]
    pub fn is_defined(lat1: f64, lat2: f64) -> bool {
        // PROJ's tolerance, 1e-10 radian
        lat1.abs() < 90.0 && lat2.abs() < 90.0 && (lat1 + lat2).to_radians().abs() > 1e-10
    }

    /// The projection of standard parallels `lat1` and `lat2` (one tangent parallel when equal), origin at `lat0`,
    /// `lon0` (degrees) with false easting and northing `x0`, `y0` (metres)
    #[must_use]
    pub fn new(ellipsoid: Ellipsoid, (lat0, lon0): (f64, f64), (lat1, lat2): (f64, f64), (x0, y0): (f64, f64)) -> Self {
        let e = ellipsoid.e;
        let m = |lat: f64| lat.cos() / (1.0 - (e * lat.sin()).powi(2)).sqrt();
        let (p0, p1, p2) = (lat0.to_radians(), lat1.to_radians(), lat2.to_radians());
        let n = if (p1 - p2).abs() < 1e-12 {
            p1.sin()
        } else {
            (m(p1) / m(p2)).ln() / (ellipsoid.isometric(p2) - ellipsoid.isometric(p1))
        };
        let c = ellipsoid.a * m(p1) / n * (n * ellipsoid.isometric(p1)).exp();

        Self {
            ellipsoid,
            n,
            c,
            rho0: c * (-n * ellipsoid.isometric(p0)).exp(),
            x0,
            y0,
            lon0: lon0.to_radians(),
            lat0: p0,
        }
    }

    /// A polar stereographic projection, the conic's limit at a pole (n = ±1, the cone flattened onto the pole's
    /// tangent plane), of the pole of `north` (else the south's), its scale true on the parallel `lat_ts` (degrees, of
    /// either sign), central meridian `lon0`, false easting and northing `x0`, `y0` (metres): EPSG's variant B
    #[must_use]
    pub fn polar(ellipsoid: Ellipsoid, north: bool, lat_ts: f64, lon0: f64, (x0, y0): (f64, f64)) -> Self {
        let n = if north { 1.0 } else { -1.0 };
        let p = lat_ts.abs().to_radians() * n;
        let m = p.cos() / (1.0 - (ellipsoid.e * p.sin()).powi(2)).sqrt();

        Self {
            ellipsoid,
            n,
            c: ellipsoid.a * m / n * (n * ellipsoid.isometric(p)).exp(),
            // The origin at the pole
            rho0: 0.0,
            x0,
            y0,
            lon0: lon0.to_radians(),
            lat0: p,
        }
    }

    /// A polar stereographic projection of scale `k0` at the pole (`north`, else the south's), central meridian `lon0`
    /// and false easting and northing (metres): EPSG's variant A, the Universal Polar Stereographic's (k0 0.994). Its
    /// `reference_latitude` is where its scale is true (81° 7′ for the UPS), the pole for k0 = 1
    #[must_use]
    pub fn polar_at_pole(ellipsoid: Ellipsoid, north: bool, k0: f64, lon0: f64, (x0, y0): (f64, f64)) -> Self {
        let n = if north { 1.0 } else { -1.0 };
        let e = ellipsoid.e;
        let c = n * 2.0 * ellipsoid.a * k0 / ((1.0 + e).powf(1.0 + e) * (1.0 - e).powf(1.0 - e)).sqrt();
        let mut conic = Self {
            ellipsoid,
            n,
            c,
            rho0: 0.0,
            x0,
            y0,
            lon0: lon0.to_radians(),
            lat0: n * std::f64::consts::FRAC_PI_2,
        };

        // The latitude of true scale: k(φ) = 1, by bisection between the pole and the equator
        if k0 < 1.0 {
            let (mut low, mut high) = (0.0, std::f64::consts::FRAC_PI_2);

            for _ in 0..60 {
                let mid = f64::midpoint(low, high);

                if conic.scale(n * mid) > 1.0 {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            conic.lat0 = n * f64::midpoint(low, high);
        }

        conic
    }

    /// The projection of one of these EPSG codes, None for another:
    ///
    /// - Lambert-93 on GRS 80: 2154, and 9793 and 9794, the same projection on RGF93's v2 and v2b, centimetres apart;
    /// - the conic conformal zones CC42 to CC50 on GRS 80: 3942 to 3950, and on v2 and v2b 9822 to 9830 and 9842 to
    ///   9850;
    /// - the polar stereographic grids on WGS 84: 3413 NSIDC's north, 3995 the Arctic's, 3031 the Antarctic's, 32661
    ///   and 32761 the Universal Polar Stereographic's
    #[must_use]
    pub fn from_epsg(code: u32) -> Option<Self> {
        let (grs80, wgs84) = (Ellipsoid::GRS80, Ellipsoid::WGS84);

        match code {
            3413 => Some(Self::polar(wgs84, true, 70.0, -45.0, (0.0, 0.0))),
            3995 => Some(Self::polar(wgs84, true, 71.0, 0.0, (0.0, 0.0))),
            3031 => Some(Self::polar(wgs84, false, -71.0, 0.0, (0.0, 0.0))),
            32661 => Some(Self::polar_at_pole(wgs84, true, 0.994, 0.0, (2_000_000.0, 2_000_000.0))),
            32761 => Some(Self::polar_at_pole(
                wgs84,
                false,
                0.994,
                0.0,
                (2_000_000.0, 2_000_000.0),
            )),
            2154 | 9793 | 9794 => Some(Self::new(grs80, (46.5, 3.0), (49.0, 44.0), (700_000.0, 6_600_000.0))),
            3942..=3950 | 9822..=9830 | 9842..=9850 => {
                // CC42 to CC50, each named by its parallel: 3900 + parallel on RGF93 v1, 9780 + on v2, 9800 + on v2b
                let lat0 = f64::from(match code {
                    3942..=3950 => code - 3900,
                    9822..=9830 => code - 9780,
                    _ => code - 9800,
                });

                Some(Self::new(
                    grs80,
                    (lat0, 3.0),
                    (lat0 - 0.75, lat0 + 0.75),
                    (1_700_000.0, (lat0 - 41.0) * 1_000_000.0 + 200_000.0),
                ))
            }
            _ => None,
        }
    }

    /// Whether it is polar (the cone flattened: every longitude round its pole)
    #[must_use]
    pub fn is_polar(&self) -> bool {
        (self.n.abs() - 1.0).abs() < 1e-12
    }

    /// Its ellipsoid
    #[must_use]
    pub fn ellipsoid(&self) -> Ellipsoid {
        self.ellipsoid
    }

    /// The cone's constant n (±1 for a polar projection)
    #[must_use]
    pub fn cone(&self) -> f64 {
        self.n
    }

    /// Central meridian (radians)
    #[must_use]
    pub fn central_meridian(&self) -> f64 {
        self.lon0
    }

    /// The latitude whose parallel sets a flat view's pixels per metre (radians): the origin's for a conic, the one
    /// where the scale is true for a polar grid
    #[must_use]
    pub fn reference_latitude(&self) -> f64 {
        self.lat0
    }

    /// ρ, the distance to the cone's apex on the plane (metres), of a latitude (radians)
    #[must_use]
    pub fn rho(&self, lat: f64) -> f64 {
        self.c * (-self.n * self.ellipsoid.isometric(lat)).exp()
    }

    /// θ, the angle round the apex (radians), of a longitude (degrees): the meridians' convergence there, the
    /// longitude taken within half a turn of the central meridian
    #[must_use]
    pub fn theta(&self, lon: f64) -> f64 {
        self.n * wrap(lon.to_radians() - self.lon0)
    }

    /// The scale factor at a latitude (radians): ρ n over the parallel's radius
    fn scale(&self, lat: f64) -> f64 {
        self.rho(lat) * self.n / self.ellipsoid.parallel_radius(lat)
    }

    /// Easting and northing (metres) of a longitude and latitude (degrees)
    #[must_use]
    pub fn forward(&self, lon: f64, lat: f64) -> DVec2 {
        let rho = self.rho(lat.to_radians());
        let (sin, cos) = sin_cos(self.theta(lon));

        DVec2::new(self.x0 + rho * sin, self.y0 + self.rho0 - rho * cos)
    }

    /// Longitude and latitude (degrees) of an easting and northing (metres); a polar projection's longitude within
    /// ±180°, another's within half a turn of the central meridian: past ±180° across the antimeridian
    #[must_use]
    pub fn inverse(&self, p: DVec2) -> DVec2 {
        let s = self.n.signum();
        let (dx, dy) = (p.x - self.x0, self.rho0 - (p.y - self.y0));
        let rho = hypot(dx, dy) * s;
        let theta = (dx * s).atan2(dy * s);
        let psi = -(rho / self.c).ln() / self.n;
        let lon = theta / self.n + self.lon0;
        let lon = if self.is_polar() { wrap(lon) } else { lon };

        DVec2::new(lon.to_degrees(), self.ellipsoid.from_isometric(psi).to_degrees())
    }

    /// The meridians' convergence at a longitude and latitude (degrees in; radians out, the grid's north clockwise
    /// from the true north), and the scale factor there (the plane's metres per metre of the ground)
    #[must_use]
    pub fn convergence_and_scale(&self, lon: f64, lat: f64) -> (f64, f64) {
        (self.theta(lon), self.scale(lat.to_radians()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lambert_93_forward_and_back() {
        // Against PROJ: `tests/proj.rs`. Here the origin, and points round France back to themselves
        let l93 = Conic::from_epsg(2154).unwrap();
        let o = l93.forward(3.0, 46.5);

        assert!((o - DVec2::new(700_000.0, 6_600_000.0)).length() < 1e-6, "{o}");

        for (lon, lat) in [(2.35, 48.85), (-4.5, 48.4), (7.75, 48.58), (9.4, 42.0)] {
            let back = l93.inverse(l93.forward(lon, lat));

            assert!((back - DVec2::new(lon, lat)).length() < 1e-9, "{back}");
        }
    }

    #[test]
    fn its_convergence_and_scale() {
        let l93 = Conic::from_epsg(2154).unwrap();
        // On the central meridian the grid's north is the north; east of it, turned clockwise; the scale true on the
        // standard parallels, below 1 between them
        let (on, k) = l93.convergence_and_scale(3.0, 46.5);

        assert!(on.abs() < 1e-12 && k < 1.0, "{on} {k}");

        let (east, k) = l93.convergence_and_scale(7.75, 49.0);

        assert!(east > 0.0, "{east}");
        assert!((k - 1.0).abs() < 1e-9, "{k}");
    }

    #[test]
    fn the_polar_stereographic_grids() {
        // Against PROJ: `tests/proj.rs`. Here every longitude round the pole, points back to themselves
        for (code, lon, lat) in [
            (3413, 15.6, 78.2),
            (3995, -150.0, 71.0),
            (3031, 166.67, -77.85),
            (32661, -45.0, 75.0),
            (32761, 30.0, -80.0),
        ] {
            let grid = Conic::from_epsg(code).unwrap();

            assert!(grid.is_polar());

            let back = grid.inverse(grid.forward(lon, lat));

            assert!((back - DVec2::new(lon, lat)).length() < 1e-9, "{code} {back}");
        }
    }

    #[test]
    fn the_cc_zones() {
        let cc49 = Conic::from_epsg(3949).unwrap();
        let o = cc49.forward(3.0, 49.0);

        assert!((o - DVec2::new(1_700_000.0, 8_200_000.0)).length() < 1e-6, "{o}");
        assert!(Conic::from_epsg(3857).is_none());
    }
}
