//! The domain computations of isard, pure: no GPU, no browser, no I/O, tested natively. The engine runs them in the
//! map (`isard-core`'s camera and relief, the 3D Tiles and point clouds placed on the body), the command line
//! (`isard-tools`) before it, on the data a team prepares: both give the same numbers.
//!
//! - `body`: the bodies' ellipsoids (the Earth's WGS 84, the Moon, Mars), ECEF to longitude, latitude and height and
//!   back, the east-north-up frames
//! - `geoid`: the IGN's geoid grids, mainland France (RAF20) and overseas: altitudes to ellipsoidal heights
//! - `projection`: the projections built in (Lambert-93, the CC zones, the polar stereographic grids, the UTM zones and
//!   the overseas territories' grids), forward and inverse, the meridians' convergence and the scale factor
//! - `crs`: the CRSs built in by EPSG code or name, the projections with longitudes and latitudes and Web Mercator
//! - `wkt`: the CRS a file says it is in (its WKT, a proj4 definition, an EPSG name), and whether its altitudes are
//!   above the geoid by default
//! - `orientation`: a vehicle's attitude, turned from a grid's north to the true north
//! - `module` (feature `module`): the geodesy module, the SDK's CRSs on the crate (`data/crs.ts`)

#![forbid(unsafe_code)]

pub mod body;
pub mod crs;
pub mod geoid;
#[cfg(feature = "module")]
mod module;
pub mod orientation;
pub mod projection;
pub mod wkt;
