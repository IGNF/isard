//! The SDK's coordinate reference systems (`packages/typescript/src/geodesy/crs.ts`) on `isard-geodesy`'s
//! projections: a point at a time (its two numbers left in `out`, no allocation), or an array of points converted in
//! place, one call for all of them.

use glam::DVec2;
use isard_geodesy::crs::{Crs, area_of_use as area_of, epsg_code as code_of};
use isard_geodesy::projection::{Conic, Ellipsoid, Projection, Transverse};
use std::sync::atomic::{AtomicU64, Ordering};
use wasm_bindgen::prelude::*;

/// The two numbers of the last point converted (their bits), read by the page in the module's memory
static OUT: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// Where `Converter::forward` and `inverse` leave their two numbers (f64), in the module's memory
#[wasm_bindgen]
#[must_use]
pub fn out() -> *const f64 {
    OUT.as_ptr().cast()
}

fn write(p: DVec2) {
    OUT[0].store(p.x.to_bits(), Ordering::Relaxed);
    OUT[1].store(p.y.to_bits(), Ordering::Relaxed);
}

/// The EPSG code of a CRS name: `EPSG:2154`, `urn:ogc:def:crs:EPSG::2154`, `urn:ogc:def:crs:EPSG:6.3:2154`,
/// `http://www.opengis.net/def/crs/EPSG/0/2154`; `CRS:84`, `OGC:CRS84` and the IGN's `IGNF:WGS84G` are 4326, its
/// `IGNF:LAMB93` 2154, the old names of Web Mercator 3857. Undefined for another name
#[cfg_attr(isard_api, api(function, module = "geodesy"))]
#[wasm_bindgen(js_name = epsgCode)]
#[must_use]
pub fn epsg_code(name: &str) -> Option<u32> {
    code_of(name)
}

/// The area of use of an EPSG code, `[west, south, east, north]` in degrees (`isard_geodesy::crs::area_of_use`)
#[wasm_bindgen(js_name = areaOfUse)]
#[must_use]
pub fn area_of_use(code: u32) -> Option<Vec<f64>> {
    area_of(code).map(Vec::from)
}

/// A CRS's conversions between longitudes and latitudes (degrees) and its coordinates
#[wasm_bindgen]
pub struct Converter {
    crs: Crs,
}

impl Converter {
    fn of(crs: Crs) -> Self {
        Self { crs }
    }
}

#[wasm_bindgen]
impl Converter {
    /// A built-in CRS by EPSG code (`Crs::from_epsg`), undefined for another
    #[must_use]
    pub fn epsg(code: u32) -> Option<Self> {
        Crs::from_epsg(code).map(Self::of)
    }

    /// Lambert Conformal Conic (EPSG 9802) on the ellipsoid of semi-major axis `a` and flattening `f`
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "the projection's parameters, as JavaScript gives them"
    )]
    pub fn lcc(a: f64, f: f64, lat0: f64, lon0: f64, lat1: f64, lat2: f64, x0: f64, y0: f64) -> Self {
        let conic = Conic::new(Ellipsoid::new(a, f), (lat0, lon0), (lat1, lat2), (x0, y0));

        Self::of(Crs::Projected(Projection::Conic(conic)))
    }

    /// Polar stereographic: of a standard parallel `lat_ts` (variant B), or of scale `k0` at the pole where `lat_ts`
    /// is NaN (variant A)
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "the projection's parameters, as JavaScript gives them"
    )]
    pub fn polar(a: f64, f: f64, north: bool, lat_ts: f64, k0: f64, lon0: f64, x0: f64, y0: f64) -> Self {
        let ellipsoid = Ellipsoid::new(a, f);
        let conic = if lat_ts.is_nan() {
            Conic::polar_at_pole(ellipsoid, north, k0, lon0, (x0, y0))
        } else {
            Conic::polar(ellipsoid, north, lat_ts, lon0, (x0, y0))
        };

        Self::of(Crs::Projected(Projection::Conic(conic)))
    }

    /// Transverse Mercator (EPSG 9807)
    #[must_use]
    pub fn tm(a: f64, f: f64, lon0: f64, k0: f64, x0: f64, y0: f64) -> Self {
        let transverse = Transverse::new(Ellipsoid::new(a, f), lon0, k0, (x0, y0));

        Self::of(Crs::Projected(Projection::Transverse(transverse)))
    }

    /// A longitude and latitude to the CRS's coordinates, left in `out`
    pub fn forward(&self, lon: f64, lat: f64) {
        write(self.crs.forward(lon, lat));
    }

    /// The CRS's coordinates to a longitude and latitude, left in `out`
    pub fn inverse(&self, x: f64, y: f64) {
        write(self.crs.inverse(DVec2::new(x, y)));
    }

    /// Longitudes and latitudes to the CRS's coordinates, in place: `stride` numbers a point, the rest left alone
    #[wasm_bindgen(js_name = forwardMany)]
    pub fn forward_many(&self, points: &mut [f64], stride: usize) {
        if stride == 2 {
            self.crs.forward_many(points.as_chunks_mut::<2>().0);
        } else {
            self.crs.forward_strided(points, stride);
        }
    }

    /// The CRS's coordinates to longitudes and latitudes, in place, `stride` numbers a point (`forwardMany`'s inverse)
    #[wasm_bindgen(js_name = inverseMany)]
    pub fn inverse_many(&self, points: &mut [f64], stride: usize) {
        if stride == 2 {
            self.crs.inverse_many(points.as_chunks_mut::<2>().0);
        } else {
            self.crs.inverse_strided(points, stride);
        }
    }

    /// The meridians' convergence at a longitude and latitude (degrees, the grid's north clockwise from the true
    /// north)
    #[must_use]
    pub fn convergence(&self, lon: f64, lat: f64) -> f64 {
        self.crs.convergence(lon, lat).to_degrees()
    }
}
