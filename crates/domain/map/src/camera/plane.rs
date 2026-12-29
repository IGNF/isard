//! A flat view in a projected CRS in place of Web Mercator's plane (iTowns' `PlanarView`), its projection one of
//! `isard_geodesy::projection`: a conic one (Lambert-93, the CC zones, the polar grids: `conic.rs`) or a transverse
//! Mercator one (the UTM zones, the French overseas territories' grids: `transverse.rs`). The data stays in Mercator,
//! each point placed on the plane from its offset to the view's center, the plane's north the grid's.

use super::{ConicFrame, TransverseFrame};
use glam::DVec2;
use isard_geodesy::projection::Projection;
use std::f64::consts::PI;

/// Lowest zoom of a conic plane: a continent across, what a projection of a country draws
const CONIC_MIN_ZOOM: f64 = 3.0;
/// Lowest zoom of a transverse plane: a zone across, its series within a pixel there
const TRANSVERSE_MIN_ZOOM: f64 = 5.0;

/// Longitudes a conic plane draws either side of its central meridian (radians): its fan (n × 2π round) still clear of
/// itself
const CONIC_REACH: f64 = 2.0;
/// Longitudes a transverse plane draws either side of its central meridian (radians): its series stays within a pixel
/// there at the zooms it is drawn at (`TRANSVERSE_MIN_ZOOM`), at the latitude of a center on that meridian. At the
/// lowest zoom it is less exact far to the north of the center: some 2 px off 29° north of a center at 16° N
const TRANSVERSE_REACH: f64 = 0.5;

/// The lowest zoom a plane is drawn at
#[must_use]
pub fn min_zoom(plane: &Projection) -> f64 {
    match plane {
        Projection::Conic(_) => CONIC_MIN_ZOOM,
        Projection::Transverse(_) => TRANSVERSE_MIN_ZOOM,
    }
}

/// Whether a band of Mercator x (`west` to `east`, 0 to 1) has longitudes a plane draws: within its reach of its
/// central meridian (past which a cone wraps round onto itself, a transverse series leaves its pixel); every longitude
/// round the pole of a polar plane
#[must_use]
pub fn reaches(plane: &Projection, west: f64, east: f64) -> bool {
    let reach = match plane {
        Projection::Conic(c) if c.is_polar() => return true,
        Projection::Conic(_) => CONIC_REACH,
        Projection::Transverse(_) => TRANSVERSE_REACH,
    };
    let lon = |x: f64| x * 2.0 * PI - PI;
    let lon0 = plane.central_meridian();

    lon(east) - lon0 >= -reach && lon(west) - lon0 <= reach
}

/// A view's plane in its projection around its center
#[derive(Clone, Copy, Debug)]
pub enum PlaneFrame {
    /// A conic plane's
    Conic(ConicFrame),
    /// A transverse plane's
    Transverse(TransverseFrame),
}

impl PlaneFrame {
    /// The plane of `plane` around Mercator point `center`, the world `world_size` pixels wide
    #[must_use]
    pub fn new(plane: Projection, center: DVec2, world_size: f64) -> Self {
        match plane {
            Projection::Conic(c) => Self::Conic(ConicFrame::new(c, center, world_size)),
            Projection::Transverse(t) => Self::Transverse(TransverseFrame::new(t, center, world_size)),
        }
    }

    /// Its projection
    #[must_use]
    pub fn plane(&self) -> Projection {
        match self {
            Self::Conic(f) => Projection::Conic(f.conic),
            Self::Transverse(f) => Projection::Transverse(f.transverse),
        }
    }

    /// The view's center in the projection (easting, northing, metres)
    #[must_use]
    pub fn center(&self) -> DVec2 {
        match self {
            Self::Conic(f) => f.center,
            Self::Transverse(f) => f.center,
        }
    }

    /// Pixels per metre of the projection, the same wherever the view goes
    #[must_use]
    pub fn pixels_per_metre(&self) -> f64 {
        match self {
            Self::Conic(f) => f.pixels_per_metre,
            Self::Transverse(f) => f.pixels_per_metre,
        }
    }

    /// The local frame's plane (pixels, x east, y south) of a Mercator point
    #[must_use]
    pub fn offset(&self, m: DVec2) -> DVec2 {
        match self {
            Self::Conic(f) => f.offset(m),
            Self::Transverse(f) => f.offset(m),
        }
    }

    /// The Mercator point of a place on the local frame's plane (pixels)
    #[must_use]
    pub fn mercator(&self, p: DVec2) -> DVec2 {
        match self {
            Self::Conic(f) => f.mercator(p),
            Self::Transverse(f) => f.mercator(p),
        }
    }

    /// The directions of the east and the north at a Mercator point on the plane (unit, y south): turned anticlockwise
    /// by the meridians' convergence there, the grid's north the plane's up; and how many pixels a metre of the ground
    /// spans there (the projection's scale factor)
    #[must_use]
    pub fn axes(&self, m: DVec2) -> (DVec2, DVec2, f64) {
        let g = isard_geodesy::crs::lon_lat(m);
        let (convergence, scale) = self.plane().convergence_and_scale(g.x, g.y);
        let (sin, cos) = convergence.sin_cos();

        (
            DVec2::new(cos, -sin),
            DVec2::new(-sin, -cos),
            scale * self.pixels_per_metre(),
        )
    }

    /// Its uniforms in `view.wgsl` (`plane`): a conic plane's two vec4 then zeros (`ConicFrame::uniforms`), a
    /// transverse plane's four (`TransverseFrame::uniforms`); the second's z tells them apart (1, 2)
    #[must_use]
    pub fn uniforms(&self) -> [[f32; 4]; 4] {
        match self {
            Self::Conic(f) => {
                let [a, b] = f.uniforms();

                [a, b, [0.0; 4], [0.0; 4]]
            }
            Self::Transverse(f) => f.uniforms(),
        }
    }
}
