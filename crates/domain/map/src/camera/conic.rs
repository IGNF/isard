//! A flat view in a Lambert conformal conic projection (Lambert-93, the CC zones, the polar stereographic grids:
//! `isard_geodesy::projection::Conic`) in place of Web Mercator's plane, as iTowns' `PlanarView` draws France: the data
//! stays in Mercator, each point placed on the plane of the projection (`ConicFrame::offset`, `view.wgsl`'s
//! `project_up` on the GPU), the plane's north the grid's.
//!
//! On the plane, a point's place against the view's center comes from its Mercator offset from it, not from its
//! coordinates: the conic is a function of the isometric latitude, which Mercator's y measures, and of the longitude,
//! its x. The GPU's 32-bit floats then keep the plane's precision at street level.

use glam::DVec2;
use isard_geodesy::projection::Conic;
use std::f64::consts::PI;

/// A view's plane in a conic projection: its center's place, its scale, what `view.wgsl` reads
#[derive(Clone, Copy, Debug)]
pub struct ConicFrame {
    /// The projection
    pub conic: Conic,
    /// The view's center (easting, northing, metres)
    pub center: DVec2,
    /// Pixels per metre of the projection: Web Mercator's at the projection's reference latitude
    /// (`Conic::reference_latitude`) at this zoom, the same wherever the view goes
    pub pixels_per_metre: f64,
    /// ρ and θ at the center
    rho: f64,
    theta: f64,
    /// What the ellipsoid takes off the sphere's isometric latitude at the center: e·atanh(e·sin φ)
    isometric_correction: f64,
}

impl ConicFrame {
    /// The plane of `conic` around Mercator point `center`, the world `world_size` pixels wide
    #[must_use]
    pub fn new(conic: Conic, center: DVec2, world_size: f64) -> Self {
        let g = isard_geodesy::crs::lon_lat(center);
        let lat = g.y.to_radians();

        Self {
            conic,
            center: conic.forward(g.x, g.y),
            pixels_per_metre: world_size / (2.0 * PI * conic.ellipsoid().a * conic.reference_latitude().cos()),
            rho: conic.rho(lat),
            theta: conic.theta(g.x),
            isometric_correction: conic.ellipsoid().isometric_correction(lat),
        }
    }

    /// The local frame's plane (pixels, x east, y south) of a Mercator point
    #[must_use]
    pub fn offset(&self, m: DVec2) -> DVec2 {
        let g = isard_geodesy::crs::lon_lat(m);
        let p = self.conic.forward(g.x, g.y) - self.center;

        DVec2::new(p.x, -p.y) * self.pixels_per_metre
    }

    /// The Mercator point of a place on the local frame's plane (pixels)
    #[must_use]
    pub fn mercator(&self, p: DVec2) -> DVec2 {
        let metres = self.center + DVec2::new(p.x, -p.y) / self.pixels_per_metre;
        let g = self.conic.inverse(metres);

        isard_geodesy::crs::mercator(g.x, g.y)
    }

    /// Its uniforms in `view.wgsl` (`conic`): the cone's constant, ρ at the center in pixels, θ at the center, the
    /// eccentricity; the isometric latitude's correction at the center, pixels per metre, 1 (a conic view)
    #[must_use]
    pub fn uniforms(&self) -> [[f32; 4]; 2] {
        [
            [
                self.conic.cone() as f32,
                (self.rho * self.pixels_per_metre) as f32,
                self.theta as f32,
                self.conic.ellipsoid().e as f32,
            ],
            [self.isometric_correction as f32, self.pixels_per_metre as f32, 1.0, 0.0],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::PlaneFrame;
    use isard_geodesy::projection::Projection;

    #[test]
    fn a_frame_places_points_round_its_center() {
        let l93 = Conic::from_epsg(2154).unwrap();
        let center = isard_geodesy::crs::mercator(2.35, 48.85);
        let frame = ConicFrame::new(l93, center, 512.0 * 2f64.powi(15));

        assert!(frame.offset(center).length() < 1e-6);
        // A kilometre east of the center, some 1 km of pixels at this zoom, turned by the meridians' convergence
        let east = isard_geodesy::crs::mercator(2.35 + 1.0 / 73.2, 48.85);
        let (e, _, k) = PlaneFrame::Conic(frame).axes(center);
        let d = frame.offset(east);

        assert!((d.normalize() - e).length() < 1e-4, "{d} {e}");
        assert!((d.length() / k - 1000.0).abs() < 20.0, "{}", d.length() / k);
        // Back to Mercator
        assert!((frame.mercator(d) - east).length() < 1e-12);
    }

    #[test]
    fn a_polar_plane_reaches_every_longitude() {
        let grid = Projection::from_epsg(3413).unwrap();
        let l93 = Projection::from_epsg(2154).unwrap();

        assert!(super::super::reaches(&grid, 0.0, 1.0));
        // Lambert-93's fan: France, not the antipodes
        assert!(super::super::reaches(&l93, 0.5, 0.51));
        assert!(!super::super::reaches(&l93, 0.0, 0.01));
    }
}
