//! The projections built in: Lambert's conformal conic (Lambert-93, the CC zones) and the polar stereographic grids
//! (`conic`), the transverse Mercator (the UTM zones, the French overseas territories' grids: `transverse`), on any
//! ellipsoid (`Ellipsoid`: GRS 80 and WGS 84 for the EPSG codes);
//! each forward and inverse, with its meridians' convergence and scale factor. The engine places its flat views with
//! them, the command line reprojects data with them, both checked against PROJ on the reference points of
//! `tests/fixtures/crs.json`.

mod complex;
mod conic;
mod ellipsoid;
mod transverse;

pub use complex::Complex;
pub use conic::Conic;
pub use ellipsoid::{Ellipsoid, wrap};
pub use transverse::Transverse;

use glam::DVec2;

/// A projection built in
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Projection {
    /// Lambert-93, the CC zones, the polar stereographic grids
    Conic(Conic),
    /// The UTM zones, the French overseas territories' grids
    Transverse(Transverse),
}

impl Projection {
    /// The projection of an EPSG code: a conic one (`Conic::from_epsg`), else a transverse one
    /// (`Transverse::from_epsg`); None for another
    #[must_use]
    pub fn from_epsg(code: u32) -> Option<Self> {
        Conic::from_epsg(code)
            .map(Self::Conic)
            .or_else(|| Transverse::from_epsg(code).map(Self::Transverse))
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

    /// Its ellipsoid
    #[must_use]
    pub fn ellipsoid(&self) -> Ellipsoid {
        match self {
            Self::Conic(c) => c.ellipsoid(),
            Self::Transverse(t) => t.ellipsoid(),
        }
    }

    /// Central meridian (radians)
    #[must_use]
    pub fn central_meridian(&self) -> f64 {
        match self {
            Self::Conic(c) => c.central_meridian(),
            Self::Transverse(t) => t.central_meridian(),
        }
    }

    /// The meridians' convergence at a longitude and latitude (degrees in; radians out, the grid's north clockwise
    /// from the true north) and the scale factor there (the plane's metres per metre of the ground)
    #[must_use]
    pub fn convergence_and_scale(&self, lon: f64, lat: f64) -> (f64, f64) {
        match self {
            Self::Conic(c) => c.convergence_and_scale(lon, lat),
            Self::Transverse(t) => t.convergence_and_scale(lon, lat),
        }
    }
}

#[cfg(test)]
mod tests;
