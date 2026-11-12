//! A flat view in a Lambert conformal conic projection (Lambert-93, the CC zones) in place of Web Mercator's plane, as
//! iTowns' `PlanarView` draws France: the data stays in Mercator, each point placed on the plane of the projection
//! (`ConicFrame::offset`, `view.wgsl`'s `project_up` on the GPU), the plane's north the grid's north.
//!
//! On the plane, a point's place against the view's center comes from its Mercator offset from it, not from its
//! coordinates: the conic is a function of the isometric latitude, which Mercator's y measures, and of the longitude,
//! its x. On the sphere, ρ = ρ₀ e^(−n ψ) and θ = n (λ − λ₀); on the ellipsoid, ψ less the term of its eccentricity
//! (`e atanh(e sin φ)`), small and smooth. The GPU's 32-bit floats then keep the plane's precision at street level.

use glam::DVec2;
use std::f64::consts::PI;

/// GRS 80, the ellipsoid of RGF93 (Lambert-93's datum, WGS 84's within a few centimetres): semi-major axis (m),
/// first eccentricity
pub(super) const GRS80_A: f64 = 6_378_137.0;
pub(super) const GRS80_E: f64 = 0.081_819_191_042_815_8;

/// Longitudes a conic plane draws either side of its central meridian (radians): its fan (n × 2π round) still clear of
/// itself
const CONIC_REACH: f64 = 2.0;

/// A Lambert conformal conic projection, secant, on GRS 80
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conic {
    /// The cone's constant
    n: f64,
    /// ρ at the equator's isometric latitude 0 (metres): ρ = c e^(−n ψ)
    c: f64,
    /// ρ at the latitude of origin, the false easting and northing (metres)
    rho0: f64,
    x0: f64,
    y0: f64,
    /// Central meridian (radians)
    lon0: f64,
    /// Latitude of origin (radians): the plane's scale is Web Mercator's there (`ConicFrame::new`)
    lat0: f64,
}

/// Isometric latitude on the ellipsoid (radians in, unitless out)
pub(super) fn isometric(lat: f64) -> f64 {
    let s = lat.sin();

    (PI / 4.0 + lat / 2.0).tan().ln() - GRS80_E * (GRS80_E * s).atanh()
}

/// The eccentricity's part of the isometric latitude (`isometric` is the sphere's less this)
pub(super) fn eccentric(lat: f64) -> f64 {
    GRS80_E * (GRS80_E * lat.sin()).atanh()
}

impl Conic {
    /// The projection of standard parallels `lat1` and `lat2`, origin at `lat0`, `lon0` (degrees) with false easting
    /// and northing `x0`, `y0` (metres)
    #[must_use]
    pub fn new((lat0, lon0): (f64, f64), (lat1, lat2): (f64, f64), (x0, y0): (f64, f64)) -> Self {
        let m = |lat: f64| lat.cos() / (1.0 - (GRS80_E * lat.sin()).powi(2)).sqrt();
        let (p0, p1, p2) = (lat0.to_radians(), lat1.to_radians(), lat2.to_radians());
        let n = (m(p1) / m(p2)).ln() / (isometric(p2) - isometric(p1));
        let c = GRS80_A * m(p1) / n * (n * isometric(p1)).exp();

        Self {
            n,
            c,
            rho0: c * (-n * isometric(p0)).exp(),
            x0,
            y0,
            lon0: lon0.to_radians(),
            lat0: p0,
        }
    }

    /// A polar stereographic projection, the conic's limit at a pole (n = ±1, the cone flattened onto the pole's
    /// tangent plane), of standard parallel `lat_ts` (degrees: its scale true there, its sign the pole's), central
    /// meridian `lon0`, false easting and northing `x0`, `y0` (metres): EPSG's polar stereographic variant B
    #[must_use]
    pub fn polar(lat_ts: f64, lon0: f64, (x0, y0): (f64, f64)) -> Self {
        let n = lat_ts.signum();
        let p = lat_ts.to_radians();
        let m = p.cos() / (1.0 - (GRS80_E * p.sin()).powi(2)).sqrt();

        Self {
            n,
            c: GRS80_A * m / n * (n * isometric(p)).exp(),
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
    /// scale true near 81° 7′, which sets the view's
    #[must_use]
    pub fn polar_at_pole(north: bool, k0: f64, lon0: f64, (x0, y0): (f64, f64)) -> Self {
        let n = if north { 1.0 } else { -1.0 };
        let e = GRS80_E;

        Self {
            n,
            c: n * 2.0 * GRS80_A * k0 / ((1.0 + e).powf(1.0 + e) * (1.0 - e).powf(1.0 - e)).sqrt(),
            rho0: 0.0,
            x0,
            y0,
            lon0: lon0.to_radians(),
            lat0: (n * 81.114_528).to_radians(),
        }
    }

    /// Whether it is polar (the cone flattened: every longitude round its pole)
    #[must_use]
    pub fn is_polar(&self) -> bool {
        (self.n.abs() - 1.0).abs() < 1e-12
    }

    /// The projection of an EPSG code: Lambert-93 (2154), the conic conformal zones (3942 to 3950), the polar
    /// stereographic grids (3413 NSIDC's north, 3995 the Arctic's, 3031 the Antarctic's; 32661 and 32761 the
    /// Universal Polar Stereographic's); None for another
    #[must_use]
    pub fn from_epsg(code: u32) -> Option<Self> {
        match code {
            3413 => Some(Self::polar(70.0, -45.0, (0.0, 0.0))),
            3995 => Some(Self::polar(71.0, 0.0, (0.0, 0.0))),
            3031 => Some(Self::polar(-71.0, 0.0, (0.0, 0.0))),
            32661 => Some(Self::polar_at_pole(true, 0.994, 0.0, (2_000_000.0, 2_000_000.0))),
            32761 => Some(Self::polar_at_pole(false, 0.994, 0.0, (2_000_000.0, 2_000_000.0))),
            2154 => Some(Self::new((46.5, 3.0), (49.0, 44.0), (700_000.0, 6_600_000.0))),
            3942..=3950 => {
                let lat0 = f64::from(code - 3900);

                Some(Self::new(
                    (lat0, 3.0),
                    (lat0 - 0.75, lat0 + 0.75),
                    (1_700_000.0, (lat0 - 41.0) * 1_000_000.0 + 200_000.0),
                ))
            }
            _ => None,
        }
    }

    /// Whether a band of Mercator x (`west` to `east`, 0 to 1) has longitudes the plane draws: within `CONIC_REACH` of
    /// its central meridian, past which the cone wraps round onto itself
    #[must_use]
    pub fn reaches(&self, west: f64, east: f64) -> bool {
        if self.is_polar() {
            return true;
        }

        let lon = |x: f64| x * 2.0 * PI - PI;
        let (a, b) = (lon(west) - self.lon0, lon(east) - self.lon0);

        b >= -CONIC_REACH && a <= CONIC_REACH
    }

    /// Easting and northing (metres) of a longitude and latitude (degrees)
    #[must_use]
    pub fn forward(&self, lon: f64, lat: f64) -> DVec2 {
        let rho = self.c * (-self.n * isometric(lat.to_radians())).exp();
        let theta = self.n * (lon.to_radians() - self.lon0);

        DVec2::new(self.x0 + rho * theta.sin(), self.y0 + self.rho0 - rho * theta.cos())
    }

    /// Longitude and latitude (degrees) of an easting and northing (metres)
    #[must_use]
    pub fn inverse(&self, p: DVec2) -> DVec2 {
        let (dx, dy) = (p.x - self.x0, self.rho0 - (p.y - self.y0));
        let rho = dx.hypot(dy).copysign(self.n);
        let theta = (dx * self.n.signum()).atan2(dy * self.n.signum());
        let psi = -(rho / self.c).ln() / self.n;
        // The latitude of an isometric latitude on the ellipsoid: a few fixed-point steps from the sphere's
        let mut lat = 2.0 * psi.exp().atan() - PI / 2.0;

        for _ in 0..6 {
            lat = 2.0 * (psi + eccentric(lat)).exp().atan() - PI / 2.0;
        }

        DVec2::new((theta / self.n + self.lon0).to_degrees(), lat.to_degrees())
    }
}

/// A view's plane in a conic projection: its center's place, its scale, what `view.wgsl` reads
#[derive(Clone, Copy, Debug)]
pub struct ConicFrame {
    /// The projection
    pub conic: Conic,
    /// The view's center (easting, northing, metres)
    pub center: DVec2,
    /// Pixels per metre of the projection: Web Mercator's at the latitude of origin at this zoom, the same wherever
    /// the view goes
    pub pixels_per_metre: f64,
    /// ρ and θ at the center, the eccentricity's term of its latitude
    rho: f64,
    theta: f64,
    eccentric: f64,
}

impl ConicFrame {
    /// The plane of `conic` around Mercator point `center`, the world `world_size` pixels wide
    #[must_use]
    pub fn new(conic: Conic, center: DVec2, world_size: f64) -> Self {
        let g = super::lon_lat(center);
        let lat = g.y.to_radians();

        Self {
            conic,
            center: conic.forward(g.x, g.y),
            pixels_per_metre: world_size / (2.0 * PI * GRS80_A * conic.lat0.cos()),
            rho: conic.c * (-conic.n * isometric(lat)).exp(),
            theta: conic.n * (g.x.to_radians() - conic.lon0),
            eccentric: eccentric(lat),
        }
    }

    /// The local frame's plane (pixels, x east, y south) of a Mercator point
    #[must_use]
    pub fn offset(&self, m: DVec2) -> DVec2 {
        let g = super::lon_lat(m);
        let p = self.conic.forward(g.x, g.y) - self.center;

        DVec2::new(p.x, -p.y) * self.pixels_per_metre
    }

    /// The Mercator point of a place on the local frame's plane (pixels)
    #[must_use]
    pub fn mercator(&self, p: DVec2) -> DVec2 {
        let metres = self.center + DVec2::new(p.x, -p.y) / self.pixels_per_metre;
        let g = self.conic.inverse(metres);

        super::mercator(g.x, g.y)
    }

    /// The directions of the east and the north at a Mercator point on the local frame's plane (unit, y south), and
    /// how many pixels a metre of the ground spans there (the projection's scale)
    #[must_use]
    pub fn axes(&self, m: DVec2) -> (DVec2, DVec2, f64) {
        let g = super::lon_lat(m);
        let lat = g.y.to_radians();
        let theta = self.conic.n * (g.x.to_radians() - self.conic.lon0);
        let rho = self.conic.c * (-self.conic.n * isometric(lat)).exp();
        // ρ n over the parallel's radius: the conformal scale
        let k = rho * self.conic.n * (1.0 - (GRS80_E * lat.sin()).powi(2)).sqrt() / (GRS80_A * lat.cos());
        let (sin, cos) = theta.sin_cos();

        (DVec2::new(cos, -sin), DVec2::new(-sin, -cos), k * self.pixels_per_metre)
    }

    /// Its uniforms in `view.wgsl` (`conic`): the cone's constant, ρ at the center in pixels, θ at the center, the
    /// eccentricity; the eccentricity's term at the center, pixels per metre, 1 (a conic view)
    #[must_use]
    pub fn uniforms(&self) -> [[f32; 4]; 2] {
        [
            [
                self.conic.n as f32,
                (self.rho * self.pixels_per_metre) as f32,
                self.theta as f32,
                GRS80_E as f32,
            ],
            [self.eccentric as f32, self.pixels_per_metre as f32, 1.0, 0.0],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lambert_93_forward_and_back() {
        let l93 = Conic::from_epsg(2154).unwrap();
        // As the page's Lambert-93 places them (`data/crs.ts`): the Panthéon, Brest
        let p = l93.forward(2.346_022_2, 48.846_222_2);
        let b = l93.forward(-4.5, 48.4);

        assert!((p - DVec2::new(652_006.192_7, 6_860_885.081_2)).length() < 1e-3, "{p}");
        assert!((b - DVec2::new(145_709.788_9, 6_837_422.082_6)).length() < 1e-3, "{b}");
        // The origin
        let o = l93.forward(3.0, 46.5);

        assert!((o - DVec2::new(700_000.0, 6_600_000.0)).length() < 1e-6, "{o}");

        for (lon, lat) in [(2.35, 48.85), (-4.5, 48.4), (7.75, 48.58), (9.4, 42.0)] {
            let back = l93.inverse(l93.forward(lon, lat));

            assert!((back - DVec2::new(lon, lat)).length() < 1e-9, "{back}");
        }
    }

    #[test]
    fn a_frame_places_points_round_its_center() {
        let l93 = Conic::from_epsg(2154).unwrap();
        let center = super::super::mercator(2.35, 48.85);
        let frame = ConicFrame::new(l93, center, 512.0 * 2f64.powi(15));

        assert!(frame.offset(center).length() < 1e-6);
        // A kilometre east of the center, some 1 km of pixels at this zoom, turned by the meridians' convergence
        let east = super::super::mercator(2.35 + 1.0 / 73.2, 48.85);
        let (e, _, k) = frame.axes(center);
        let d = frame.offset(east);

        assert!((d.normalize() - e).length() < 1e-4, "{d} {e}");
        assert!((d.length() / k - 1000.0).abs() < 20.0, "{}", d.length() / k);
        // Back to Mercator
        assert!((frame.mercator(d) - east).length() < 1e-12);
    }

    #[test]
    fn the_polar_stereographic_grids() {
        // As PROJ 9.8 places them (cs2cs EPSG:4326 EPSG:…; the UPS grids' northing first, their axes' order)
        for (code, lon, lat, x, y) in [
            (3413, -45.0, 75.0, 0.0, -1_633_879.497_5),
            (3413, 15.6, 78.2, 1_117_433.721_9, -629_641.543_2),
            (3031, 166.67, -77.85, 305_467.162_7, -1_289_201.537_7),
            (3031, -60.0, -65.0, -2_388_932.766_9, 1_379_250.976),
            (32661, 0.0, 85.0, 2_000_000.0, 1_444_542.608_6),
            (32661, -45.0, 75.0, 815_914.202_6, 815_914.202_6),
            (32761, 30.0, -80.0, 2_556_475.568_5, 2_963_843.957_8),
        ] {
            let grid = Conic::from_epsg(code).unwrap();
            let p = grid.forward(lon, lat);

            assert!(grid.is_polar() && grid.reaches(0.0, 1.0));
            assert!((p - DVec2::new(x, y)).length() < 1e-2, "{code} {p}");

            let back = grid.inverse(p);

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
