//! A flat view in a projected CRS in place of Web Mercator's plane (iTowns' `PlanarView`): a conic projection
//! (Lambert-93, the CC zones: `conic.rs`) or a transverse Mercator one (the UTM zones, the French overseas
//! territories' grids: `transverse.rs`). The data stays in Mercator, each point placed on the plane from its offset to
//! the view's center, the plane's north the grid's.

use super::{Conic, ConicFrame, Transverse, TransverseFrame};
use glam::DVec2;

/// Lowest zoom of a conic plane: a continent across, what a projection of a country draws
const CONIC_MIN_ZOOM: f64 = 3.0;
/// Lowest zoom of a transverse plane: a zone across, its series within a pixel there
const TRANSVERSE_MIN_ZOOM: f64 = 5.0;

/// The projection of a flat view
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Plane {
    /// Lambert-93, the CC zones
    Conic(Conic),
    /// The UTM zones, the French overseas territories' grids
    Transverse(Transverse),
}

impl Plane {
    /// The projection of an EPSG code: a conic one (`Conic::from_epsg`), else a transverse one
    /// (`Transverse::from_epsg`); None for another
    #[must_use]
    pub fn from_epsg(code: u32) -> Option<Self> {
        Conic::from_epsg(code)
            .map(Self::Conic)
            .or_else(|| Transverse::from_epsg(code).map(Self::Transverse))
    }

    /// The lowest zoom the plane is drawn at
    #[must_use]
    pub fn min_zoom(&self) -> f64 {
        match self {
            Self::Conic(_) => CONIC_MIN_ZOOM,
            Self::Transverse(_) => TRANSVERSE_MIN_ZOOM,
        }
    }

    /// Easting and northing (metres) of a longitude and latitude (degrees)
    #[must_use]
    pub fn forward(&self, lon: f64, lat: f64) -> DVec2 {
        match self {
            Self::Conic(c) => c.forward(lon, lat),
            Self::Transverse(t) => t.forward(lon, lat),
        }
    }

    /// Longitude and latitude (degrees) of an easting and northing (metres)
    #[must_use]
    pub fn inverse(&self, p: DVec2) -> DVec2 {
        match self {
            Self::Conic(c) => c.inverse(p),
            Self::Transverse(t) => t.inverse(p),
        }
    }

    /// Whether a band of Mercator x (`west` to `east`, 0 to 1) has longitudes the plane draws
    #[must_use]
    pub fn reaches(&self, west: f64, east: f64) -> bool {
        match self {
            Self::Conic(c) => c.reaches(west, east),
            Self::Transverse(t) => t.reaches(west, east),
        }
    }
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
    pub fn new(plane: Plane, center: DVec2, world_size: f64) -> Self {
        match plane {
            Plane::Conic(c) => Self::Conic(ConicFrame::new(c, center, world_size)),
            Plane::Transverse(t) => Self::Transverse(TransverseFrame::new(t, center, world_size)),
        }
    }

    /// Its projection
    #[must_use]
    pub fn plane(&self) -> Plane {
        match self {
            Self::Conic(f) => Plane::Conic(f.conic),
            Self::Transverse(f) => Plane::Transverse(f.transverse),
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

    /// The directions of the east and the north at a Mercator point on the plane (unit, y south), and how many pixels
    /// a metre of the ground spans there
    #[must_use]
    pub fn axes(&self, m: DVec2) -> (DVec2, DVec2, f64) {
        match self {
            Self::Conic(f) => f.axes(m),
            Self::Transverse(f) => f.axes(m),
        }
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
