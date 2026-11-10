//! A flat view in a transverse Mercator projection (the UTM zones: the French overseas territories' grids) in place of
//! Web Mercator's plane, as a conic plane is drawn (`conic.rs`): the data stays in Mercator, each point placed on the
//! plane from its offset to the view's center.
//!
//! The projection is conformal: a function of one complex variable, the isometric coordinate ζ = ψ + i λ (the
//! isometric latitude, which Mercator's y measures, and the longitude, its x). Around the view's center it is a power
//! series in the offset δ = ζ − ζc; the GPU sums its first terms (`view.wgsl`'s `isard_series_offset`), their coefficients
//! worked out here in f64 (`TransverseFrame::new`), the 32-bit floats then exact at street level and within a pixel
//! over a territory. The projection itself, exact to the millimetre over a zone (Krüger's series to the fourth order of
//! the third flattening, as `data/crs.ts`), places the camera and turns the plane back into longitudes and latitudes.

use super::conic::{GRS80_A, GRS80_E, eccentric, isometric};
use glam::DVec2;
use std::f64::consts::PI;

/// GRS 80's flattening (its third flattening `n` below)
const GRS80_F: f64 = 1.0 / 298.257_222_101;

/// Longitudes a transverse plane draws either side of its central meridian (radians): its series stays within a pixel
/// there at the zooms it is drawn at (`TRANSVERSE_MIN_ZOOM`)
const TRANSVERSE_REACH: f64 = 0.5;

/// Terms of the plane's series around the view's center (`TransverseFrame::uniforms`)
const TERMS: usize = 5;

/// Points on the circle round the center its coefficients are read from (Cauchy's formula), and its radius (of the
/// isometric coordinate: some 60 km)
const SAMPLES: usize = 32;
const R: f64 = 0.01;

/// The step of the derivative the axes are read from (of the isometric coordinate)
const H: f64 = 1e-6;

/// A complex number, its real part `x`, its imaginary part `y`
#[derive(Clone, Copy, Debug, PartialEq)]
struct Complex(DVec2);

impl Complex {
    const fn new(re: f64, im: f64) -> Self {
        Self(DVec2::new(re, im))
    }

    fn add(self, o: Self) -> Self {
        Self(self.0 + o.0)
    }

    fn sub(self, o: Self) -> Self {
        Self(self.0 - o.0)
    }

    fn scale(self, k: f64) -> Self {
        Self(self.0 * k)
    }

    fn mul(self, o: Self) -> Self {
        Self::new(self.0.x * o.0.x - self.0.y * o.0.y, self.0.x * o.0.y + self.0.y * o.0.x)
    }

    fn div(self, o: Self) -> Self {
        let d = o.0.length_squared();

        Self::new(
            (self.0.x * o.0.x + self.0.y * o.0.y) / d,
            (self.0.y * o.0.x - self.0.x * o.0.y) / d,
        )
    }

    fn exp(self) -> Self {
        let r = self.0.x.exp();

        Self::new(r * self.0.y.cos(), r * self.0.y.sin())
    }

    fn ln(self) -> Self {
        Self::new(self.0.length().ln(), self.0.y.atan2(self.0.x))
    }

    fn sin(self) -> Self {
        Self::new(self.0.x.sin() * self.0.y.cosh(), self.0.x.cos() * self.0.y.sinh())
    }

    /// e^(iθ)
    fn polar(theta: f64) -> Self {
        Self::new(theta.cos(), theta.sin())
    }

    /// The Gudermannian: the conformal sphere's latitude and longitude (as a transverse projection takes them) of an
    /// isometric coordinate, 2 atan(tanh(z / 2))
    fn gd(self) -> Self {
        let one = Self::new(1.0, 0.0);
        let e = self.exp();
        // tanh(z / 2) = (e^z − 1) / (e^z + 1); atan(w) = ln((1 + i w) / (1 − i w)) / 2i
        let t = e.sub(one).div(e.add(one));
        let it = Self::new(-t.0.y, t.0.x);
        let l = one.add(it).div(one.sub(it)).ln();

        // ln(…) / 2i, twice
        Self::new(l.0.y, -l.0.x)
    }

    /// Its inverse: atanh(sin w) = ln((1 + sin w) / (1 − sin w)) / 2
    fn gd_inverse(self) -> Self {
        let one = Self::new(1.0, 0.0);
        let s = self.sin();

        one.add(s).div(one.sub(s)).ln().scale(0.5)
    }
}

/// A transverse Mercator projection on GRS 80 (WGS 84's ellipsoid within a tenth of a millimetre)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transverse {
    /// Central meridian (radians)
    lon0: f64,
    /// Scale on the central meridian, false easting and northing (metres)
    k0: f64,
    x0: f64,
    y0: f64,
}

/// Krüger's series (third flattening `n`): the rectifying radius, and the coefficients from the conformal sphere to the
/// projection (α) and back (β)
struct Kruger {
    a: f64,
    alpha: [f64; 4],
    beta: [f64; 4],
}

fn kruger() -> Kruger {
    let n = GRS80_F / (2.0 - GRS80_F);
    let (n2, n3, n4) = (n * n, n * n * n, n * n * n * n);

    Kruger {
        a: GRS80_A / (1.0 + n) * (1.0 + n2 / 4.0 + n4 / 64.0),
        alpha: [
            n / 2.0 - 2.0 * n2 / 3.0 + 5.0 * n3 / 16.0 + 41.0 * n4 / 180.0,
            13.0 * n2 / 48.0 - 3.0 * n3 / 5.0 + 557.0 * n4 / 1440.0,
            61.0 * n3 / 240.0 - 103.0 * n4 / 140.0,
            49_561.0 * n4 / 161_280.0,
        ],
        beta: [
            n / 2.0 - 2.0 * n2 / 3.0 + 37.0 * n3 / 96.0 - n4 / 360.0,
            n2 / 48.0 + n3 / 15.0 - 437.0 * n4 / 1440.0,
            17.0 * n3 / 480.0 - 37.0 * n4 / 840.0,
            4397.0 * n4 / 161_280.0,
        ],
    }
}

/// w + Σ `c_j` sin(2 j w)
fn trigonometric(w: Complex, c: &[f64; 4]) -> Complex {
    c.iter().enumerate().fold(w, |sum, (j, &cj)| {
        sum.add(w.scale(2.0 * (j + 1) as f64).sin().scale(cj))
    })
}

impl Transverse {
    /// A projection of central meridian `lon0` (degrees), scale `k0` on it, false easting and northing `x0`, `y0`
    #[must_use]
    pub fn new(lon0: f64, k0: f64, (x0, y0): (f64, f64)) -> Self {
        Self {
            lon0: lon0.to_radians(),
            k0,
            x0,
            y0,
        }
    }

    /// UTM zone `zone` (1 to 60), north or south
    #[must_use]
    pub fn utm(zone: u32, south: bool) -> Self {
        Self::new(
            f64::from(zone) * 6.0 - 183.0,
            0.9996,
            (500_000.0, if south { 10_000_000.0 } else { 0.0 }),
        )
    }

    /// The projection of an EPSG code: the UTM zones of WGS 84 (32601 to 32660 north, 32701 to 32760 south), of ETRS89
    /// (25828 to 25838), and the French overseas territories' grids: the Antilles (RGAF09, 5490: UTM 20 N), French
    /// Guiana (RGFG95, 2972: 22 N), Réunion (RGR92, 2975: 40 S), Mayotte (RGM04, 4471: 38 S), Saint Pierre and
    /// Miquelon (RGSPM06, 4467: 21 N); None for another
    #[must_use]
    pub fn from_epsg(code: u32) -> Option<Self> {
        match code {
            32601..=32660 => Some(Self::utm(code - 32600, false)),
            32701..=32760 => Some(Self::utm(code - 32700, true)),
            25828..=25838 => Some(Self::utm(code - 25800, false)),
            5490 => Some(Self::utm(20, false)),
            2972 => Some(Self::utm(22, false)),
            2975 => Some(Self::utm(40, true)),
            4471 => Some(Self::utm(38, true)),
            4467 => Some(Self::utm(21, false)),
            _ => None,
        }
    }

    /// Whether a band of Mercator x (`west` to `east`, 0 to 1) has longitudes the plane draws: within
    /// `TRANSVERSE_REACH` of its central meridian
    #[must_use]
    pub fn reaches(&self, west: f64, east: f64) -> bool {
        let lon = |x: f64| x * 2.0 * PI - PI;
        let (a, b) = (lon(west) - self.lon0, lon(east) - self.lon0);

        b >= -TRANSVERSE_REACH && a <= TRANSVERSE_REACH
    }

    /// The isometric coordinate of a longitude and latitude (degrees) against the central meridian
    fn isometric(&self, lon: f64, lat: f64) -> Complex {
        Complex::new(isometric(lat.to_radians()), lon.to_radians() - self.lon0)
    }

    /// Northing and easting (metres, without the false ones) of an isometric coordinate: northing + i easting
    fn plane(&self, zeta: Complex) -> Complex {
        let k = kruger();

        trigonometric(zeta.gd(), &k.alpha).scale(self.k0 * k.a)
    }

    /// Easting and northing (metres) of a longitude and latitude (degrees)
    #[must_use]
    pub fn forward(&self, lon: f64, lat: f64) -> DVec2 {
        let w = self.plane(self.isometric(lon, lat));

        DVec2::new(self.x0 + w.0.y, self.y0 + w.0.x)
    }

    /// Longitude and latitude (degrees) of an easting and northing (metres)
    #[must_use]
    pub fn inverse(&self, p: DVec2) -> DVec2 {
        let k = kruger();
        let w = Complex::new(p.y - self.y0, p.x - self.x0).scale(1.0 / (self.k0 * k.a));
        let beta = k.beta.map(|b| -b);
        let zeta = trigonometric(w, &beta).gd_inverse();
        let psi = zeta.0.x;
        // The latitude of an isometric latitude on the ellipsoid: a few fixed-point steps from the sphere's
        let mut lat = 2.0 * psi.exp().atan() - PI / 2.0;

        for _ in 0..6 {
            lat = 2.0 * (psi + eccentric(lat)).exp().atan() - PI / 2.0;
        }

        DVec2::new((zeta.0.y + self.lon0).to_degrees(), lat.to_degrees())
    }
}

/// A view's plane in a transverse projection: its center's place, its scale, the series `view.wgsl` sums
#[derive(Clone, Copy, Debug)]
pub struct TransverseFrame {
    /// The projection
    pub transverse: Transverse,
    /// The view's center (easting, northing, metres)
    pub center: DVec2,
    /// Pixels per metre of the projection: Web Mercator's at the equator (the zones' latitude of origin) at this zoom,
    /// the same wherever the view goes
    pub pixels_per_metre: f64,
    /// The eccentricity's term of the center's latitude, and its isometric coordinate (the tests sum the series from
    /// it)
    eccentric: f64,
    #[cfg(test)]
    zeta: Complex,
    /// The series' coefficients (metres: northing + i easting for each power of δ, the first first)
    terms: [Complex; TERMS],
}

impl TransverseFrame {
    /// The plane of `transverse` around Mercator point `center`, the world `world_size` pixels wide
    #[must_use]
    pub fn new(transverse: Transverse, center: DVec2, world_size: f64) -> Self {
        let g = super::lon_lat(center);
        let zeta = transverse.isometric(g.x, g.y);
        let at = transverse.plane(zeta);
        // The coefficients by Cauchy's formula: the offsets on a circle of radius R round the center, their harmonics
        let samples: Vec<(f64, Complex)> = (0..SAMPLES)
            .map(|j| {
                let theta = 2.0 * PI * j as f64 / SAMPLES as f64;

                (
                    theta,
                    transverse.plane(zeta.add(Complex::polar(theta).scale(R))).sub(at),
                )
            })
            .collect();
        let terms = std::array::from_fn(|i| {
            let k = (i + 1) as f64;
            let sum = samples.iter().fold(Complex::new(0.0, 0.0), |s, &(theta, g)| {
                s.add(g.mul(Complex::polar(-k * theta)))
            });

            sum.scale(1.0 / (SAMPLES as f64 * R.powi(i as i32 + 1)))
        });

        Self {
            transverse,
            center: transverse.forward(g.x, g.y),
            pixels_per_metre: world_size / (2.0 * PI * GRS80_A),
            eccentric: eccentric(g.y.to_radians()),
            #[cfg(test)]
            zeta,
            terms,
        }
    }

    /// The local frame's plane (pixels, x east, y south) of a Mercator point
    #[must_use]
    pub fn offset(&self, m: DVec2) -> DVec2 {
        let g = super::lon_lat(m);
        let p = self.transverse.forward(g.x, g.y) - self.center;

        DVec2::new(p.x, -p.y) * self.pixels_per_metre
    }

    /// The Mercator point of a place on the local frame's plane (pixels)
    #[must_use]
    pub fn mercator(&self, p: DVec2) -> DVec2 {
        let metres = self.center + DVec2::new(p.x, -p.y) / self.pixels_per_metre;
        let g = self.transverse.inverse(metres);

        super::mercator(g.x, g.y)
    }

    /// The directions of the east and the north at a Mercator point on the local frame's plane (unit, y south), and
    /// how many pixels a metre of the ground spans there (the projection's scale)
    #[must_use]
    pub fn axes(&self, m: DVec2) -> (DVec2, DVec2, f64) {
        let g = super::lon_lat(m);
        let lat = g.y.to_radians();
        let zeta = self.transverse.isometric(g.x, g.y);
        // The derivative of northing + i easting along ψ (the north): the plane's north, and its east a quarter turn
        let a = self
            .transverse
            .plane(zeta.add(Complex::new(H, 0.0)))
            .sub(self.transverse.plane(zeta.sub(Complex::new(H, 0.0))))
            .scale(0.5 / H);
        let length = a.0.length();
        // Metres of the ground per unit of ψ: the parallel's radius
        let parallel = GRS80_A * lat.cos() / (1.0 - (GRS80_E * lat.sin()).powi(2)).sqrt();
        let (north, east) = (DVec2::new(a.0.y, -a.0.x) / length, DVec2::new(a.0.x, a.0.y) / length);

        (east, north, length / parallel * self.pixels_per_metre)
    }

    /// Its uniforms in `view.wgsl` (`plane`): the series' coefficients in pixels (two a vec4, the first's real and
    /// imaginary parts first); the eccentricity's term at the center, pixels per metre, 2 (a transverse view), the
    /// ellipsoid's eccentricity
    #[must_use]
    pub fn uniforms(&self) -> [[f32; 4]; 4] {
        let t = self.terms.map(|c| (c.0 * self.pixels_per_metre).as_vec2());

        [
            [t[0].x, t[0].y, t[1].x, t[1].y],
            [self.eccentric as f32, self.pixels_per_metre as f32, 2.0, GRS80_E as f32],
            [t[2].x, t[2].y, t[3].x, t[3].y],
            [t[4].x, t[4].y, 0.0, 0.0],
        ]
    }

    /// The series' place of a point (pixels, x east, y south), as `view.wgsl` sums it, from its isometric offset to
    /// the center: for the tests
    #[cfg(test)]
    fn summed(&self, m: DVec2) -> DVec2 {
        let g = super::lon_lat(m);
        let delta = self.transverse.isometric(g.x, g.y).sub(self.zeta);
        let w = self
            .terms
            .iter()
            .rev()
            .fold(Complex::new(0.0, 0.0), |s, &c| s.add(c).mul(delta));

        DVec2::new(w.0.y, -w.0.x) * self.pixels_per_metre
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utm_forward_and_back_as_the_page_projects() {
        // As `data/crs.ts` places them (millimetres against PROJ): Pointe-à-Pitre and the zone's meridian in UTM 20 N,
        // Saint-Denis of Réunion and its meridian in UTM 40 S
        let cases = [
            (
                Transverse::from_epsg(32620),
                (-61.5333, 16.2411),
                (656_749.519_0, 1_796_166.022_8),
            ),
            (Transverse::from_epsg(5490), (-63.0, 18.0), (500_000.0, 1_990_185.542_1)),
            (
                Transverse::from_epsg(32740),
                (55.4504, -20.8789),
                (338_807.609_4, 7_690_477.745_3),
            ),
            (Transverse::from_epsg(2975), (57.0, -21.0), (500_000.0, 7_677_852.361_6)),
        ];

        for (tm, (lon, lat), (x, y)) in cases {
            let tm = tm.unwrap();
            let p = tm.forward(lon, lat);

            assert!((p - DVec2::new(x, y)).length() < 2e-3, "{p}");

            let back = tm.inverse(p);

            assert!((back - DVec2::new(lon, lat)).length() < 1e-9, "{back}");
        }
        assert!(Transverse::from_epsg(2154).is_none());
    }

    #[test]
    fn the_series_places_points_as_the_projection_does() {
        let tm = Transverse::from_epsg(5490).unwrap();
        // Guadeloupe, zoom 14 and zoom 8
        let center = super::super::mercator(-61.53, 16.24);

        for (zoom, reach) in [(14, 0.02), (8, 0.6)] {
            let frame = TransverseFrame::new(tm, center, 512.0 * 2f64.powi(zoom));

            assert!(frame.offset(center).length() < 1e-6);
            for (dlon, dlat) in [(reach, 0.0), (0.0, reach), (-reach, reach / 2.0)] {
                let m = super::super::mercator(-61.53 + dlon, 16.24 + dlat);
                let (exact, summed) = (frame.offset(m), frame.summed(m));

                // Within a tenth of a pixel
                assert!((exact - summed).length() < 0.1, "zoom {zoom}: {exact} {summed}");
                assert!((frame.mercator(exact) - m).length() < 1e-12);
            }
        }
    }

    #[test]
    fn its_axes_follow_the_grid() {
        let tm = Transverse::utm(20, false);
        // On the central meridian the grid's north is the north; east of it, turned anticlockwise (the meridians
        // converge towards the pole): the east tilts north on the plane
        let frame = TransverseFrame::new(tm, super::super::mercator(-63.0, 16.0), 512.0 * 2f64.powi(14));
        let (east, north, k) = frame.axes(super::super::mercator(-63.0, 16.0));

        assert!((east - DVec2::X).length() < 1e-9 && (north - DVec2::NEG_Y).length() < 1e-9);
        assert!((k / frame.pixels_per_metre - 0.9996).abs() < 1e-6, "{k}");

        let (east, _, k) = frame.axes(super::super::mercator(-61.0, 16.0));

        assert!(east.y < 0.0, "{east}");
        assert!(k / frame.pixels_per_metre > 0.9996);
    }
}
