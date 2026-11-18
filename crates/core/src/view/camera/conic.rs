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
            pixels_per_metre: world_size / (2.0 * PI * conic.ellipsoid().a * conic.latitude_of_origin().cos()),
            rho: conic.rho(lat),
            theta: conic.theta(g.x),
            eccentric: conic.ellipsoid().eccentric(lat),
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

    /// Its uniforms in `view.wgsl` (`conic`): the cone's constant, ρ at the center in pixels, θ at the center, the
    /// eccentricity; the eccentricity's term at the center, pixels per metre, 1 (a conic view)
    #[must_use]
    pub fn uniforms(&self) -> [[f32; 4]; 2] {
        [
            [
                self.conic.cone() as f32,
                (self.rho * self.pixels_per_metre) as f32,
                self.theta as f32,
                self.conic.ellipsoid().e as f32,
            ],
            [self.eccentric as f32, self.pixels_per_metre as f32, 1.0, 0.0],
        ]
    }
}

#[cfg(test)]
mod tests;
