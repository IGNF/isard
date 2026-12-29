//! A flat view in a transverse Mercator projection (the UTM zones, the French overseas territories' grids:
//! `isard_geodesy::projection::Transverse`) in place of Web Mercator's plane, as a conic plane is drawn (`conic.rs`):
//! the data stays in Mercator, each point placed on the plane from its offset to the view's center.
//!
//! The projection is a function of the isometric coordinate ζ = ψ + i λ. Around the view's center it is a power series
//! in the offset δ = ζ − ζc; the GPU sums its first terms (`view.wgsl`'s `isard_series_offset`), their coefficients
//! worked out here in f64 (`TransverseFrame::new`), the 32-bit floats then exact at street level and within a pixel
//! over a territory. The projection itself places the camera and turns the plane back into longitudes and latitudes.

use glam::DVec2;
use isard_geodesy::projection::{Complex, Transverse};
use std::f64::consts::PI;

/// Terms of the plane's series around the view's center (`TransverseFrame::uniforms`)
const TERMS: usize = 5;

/// Points on the circle round the center the coefficients are read from (Cauchy's formula)
const SAMPLES: usize = 32;
/// The radius of that circle (in the isometric coordinate: some 60 km)
const CIRCLE_RADIUS: f64 = 0.01;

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
    /// What the ellipsoid takes off the sphere's isometric latitude at the center: e·atanh(e·sin φ)
    isometric_correction: f64,
    /// The center's isometric coordinate, which the tests sum the series from
    #[cfg(test)]
    zeta: Complex,
    /// The series' coefficients (metres: northing + i easting for each power of δ, the lowest power first)
    terms: [Complex; TERMS],
}

impl TransverseFrame {
    /// The plane of `transverse` around Mercator point `center`, the world `world_size` pixels wide
    #[must_use]
    pub fn new(transverse: Transverse, center: DVec2, world_size: f64) -> Self {
        let g = isard_geodesy::crs::lon_lat(center);
        let zeta = transverse.isometric(g.x, g.y);
        let at = transverse.plane(zeta);
        // The coefficients by Cauchy's formula: the offsets on a circle round the center, their harmonics
        let samples: Vec<(f64, Complex)> = (0..SAMPLES)
            .map(|j| {
                let theta = 2.0 * PI * j as f64 / SAMPLES as f64;

                (
                    theta,
                    transverse.plane(zeta + Complex::polar(theta).scale(CIRCLE_RADIUS)) - at,
                )
            })
            .collect();
        let terms = std::array::from_fn(|i| {
            let k = (i + 1) as f64;
            let sum = samples.iter().fold(Complex::new(0.0, 0.0), |s, &(theta, g)| {
                s + g * Complex::polar(-k * theta)
            });

            sum.scale(1.0 / (SAMPLES as f64 * CIRCLE_RADIUS.powi(i as i32 + 1)))
        });

        Self {
            transverse,
            center: transverse.forward(g.x, g.y),
            pixels_per_metre: world_size / (2.0 * PI * transverse.ellipsoid().a),
            isometric_correction: transverse.ellipsoid().isometric_correction(g.y.to_radians()),
            #[cfg(test)]
            zeta,
            terms,
        }
    }

    /// The local frame's plane (pixels, x east, y south) of a Mercator point
    #[must_use]
    pub fn offset(&self, m: DVec2) -> DVec2 {
        let g = isard_geodesy::crs::lon_lat(m);
        let p = self.transverse.forward(g.x, g.y) - self.center;

        DVec2::new(p.x, -p.y) * self.pixels_per_metre
    }

    /// The Mercator point of a place on the local frame's plane (pixels)
    #[must_use]
    pub fn mercator(&self, p: DVec2) -> DVec2 {
        let metres = self.center + DVec2::new(p.x, -p.y) / self.pixels_per_metre;
        let g = self.transverse.inverse(metres);

        isard_geodesy::crs::mercator(g.x, g.y)
    }

    /// Its uniforms in `view.wgsl` (`plane`): the series' coefficients in pixels (two a vec4, the first's real and
    /// imaginary parts first); the isometric latitude's correction at the center, pixels per metre, 2 (a transverse
    /// view), the ellipsoid's eccentricity
    #[must_use]
    pub fn uniforms(&self) -> [[f32; 4]; 4] {
        let t = self.terms.map(|c| (c.0 * self.pixels_per_metre).as_vec2());

        [
            [t[0].x, t[0].y, t[1].x, t[1].y],
            [
                self.isometric_correction as f32,
                self.pixels_per_metre as f32,
                2.0,
                self.transverse.ellipsoid().e as f32,
            ],
            [t[2].x, t[2].y, t[3].x, t[3].y],
            [t[4].x, t[4].y, 0.0, 0.0],
        ]
    }

    /// The series' place of a point (pixels, x east, y south), as `view.wgsl` sums it, from its isometric offset to
    /// the center: for the tests
    #[cfg(test)]
    fn summed(&self, m: DVec2) -> DVec2 {
        let g = isard_geodesy::crs::lon_lat(m);
        let delta = self.transverse.isometric(g.x, g.y) - self.zeta;
        let w = self
            .terms
            .iter()
            .rev()
            .fold(Complex::new(0.0, 0.0), |s, &c| (s + c) * delta);

        DVec2::new(w.0.y, -w.0.x) * self.pixels_per_metre
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::PlaneFrame;

    #[test]
    fn the_series_places_points_as_the_projection_does() {
        let tm = Transverse::from_epsg(5490).unwrap();
        // Guadeloupe, zoom 14 and zoom 8
        let center = isard_geodesy::crs::mercator(-61.53, 16.24);

        for (zoom, reach) in [(14, 0.02), (8, 0.6)] {
            let frame = TransverseFrame::new(tm, center, 512.0 * 2f64.powi(zoom));

            assert!(frame.offset(center).length() < 1e-6);
            for (dlon, dlat) in [(reach, 0.0), (0.0, reach), (-reach, reach / 2.0)] {
                let m = isard_geodesy::crs::mercator(-61.53 + dlon, 16.24 + dlat);
                let (exact, summed) = (frame.offset(m), frame.summed(m));

                // Within a tenth of a pixel
                assert!((exact - summed).length() < 0.1, "zoom {zoom}: {exact} {summed}");
                assert!((frame.mercator(exact) - m).length() < 1e-12);
            }
        }
    }

    #[test]
    fn the_series_stays_within_a_pixel_across_its_longitudes_at_the_lowest_zoom() {
        // UTM zone 20, on its central meridian, at the lowest zoom a transverse plane is drawn at: points as far
        // east and west as it draws (0.5 rad)
        let tm = Transverse::utm(isard_geodesy::projection::Ellipsoid::GRS80, 20, false);
        let reach = 0.5f64.to_degrees();

        for lat in [0.0, 16.0, 25.0, 45.0, 55.0] {
            let frame = TransverseFrame::new(tm, isard_geodesy::crs::mercator(-63.0, lat), 512.0 * 2f64.powi(5));

            for dlon in [reach, -reach] {
                let m = isard_geodesy::crs::mercator(-63.0 + dlon, lat);
                let error = (frame.offset(m) - frame.summed(m)).length();

                assert!(error < 1.0, "latitude {lat}, {dlon}: {error} px");
            }
        }
    }

    #[test]
    fn its_axes_follow_the_grid() {
        let tm = Transverse::utm(isard_geodesy::projection::Ellipsoid::GRS80, 20, false);
        // On the central meridian the grid's north is the north; east of it, turned anticlockwise (the meridians
        // converge towards the pole): the east tilts north on the plane
        let frame = PlaneFrame::Transverse(TransverseFrame::new(
            tm,
            isard_geodesy::crs::mercator(-63.0, 16.0),
            512.0 * 2f64.powi(14),
        ));
        let (east, north, k) = frame.axes(isard_geodesy::crs::mercator(-63.0, 16.0));

        assert!((east - DVec2::X).length() < 1e-9 && (north - DVec2::NEG_Y).length() < 1e-9);
        assert!((k / frame.pixels_per_metre() - 0.9996).abs() < 1e-6, "{k}");

        let (east, _, k) = frame.axes(isard_geodesy::crs::mercator(-61.0, 16.0));

        assert!(east.y < 0.0, "{east}");
        assert!(k / frame.pixels_per_metre() > 0.9996);
    }
}
