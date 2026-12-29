//! The domain computations of isard, pure: no GPU, no browser, no I/O, tested natively. The map runs them for its
//! camera's flat views and its relief, and to place the 3D Tiles and point clouds on the body; the command line runs
//! them before the map, on the data a team prepares. Both give the same numbers.
//!
//! - `body`: the bodies' ellipsoids (the Earth's WGS 84, the Moon, Mars), ECEF to longitude, latitude and height and
//!   back, the east-north-up frames
//! - `geoid`: the IGN's geoid grids, mainland France (RAF20), Corsica (RAC23) and overseas: altitudes to ellipsoidal
//!   heights
//! - `projection`: the projections built in (Lambert-93, the CC zones, the polar stereographic grids, the UTM zones and
//!   the overseas territories' grids), forward and inverse, the meridians' convergence and the scale factor
//! - `crs`: the CRSs built in by EPSG code or name, the projections with longitudes and latitudes and Web Mercator
//! - `datum`: the datums taken as WGS 84, others being refused: no datum shift is computed
//! - `proj4`: a proj4 definition read into a CRS (Lambert conformal conic, transverse Mercator and UTM, polar
//!   stereographic), on WGS 84's datum, without PROJ
//! - `mgrs`: UTM and MGRS, a position written and read as defence and civil security teams give it
//! - `coordinate_text`: a coordinate written as text, in French for a person (`652 000`) or plain to be pasted
//! - `wkt`: a CRS's WKT text read into its tree
//! - `file_crs`: the CRS a file says it is in (its WKT, a proj4 definition, an EPSG name), whether its altitudes are
//!   above the geoid by default, and the CRS a `.prj` describes (built in, or made from its parameters)
//! - `orientation`: a vehicle's attitude, turned from a grid's north to the true north
//!
//! The SDK reaches these computations through the geodesy module (`isard_geodesy_bg.wasm`), whose JavaScript boundary
//! lives in its own crate, `isard-bindings-geodesy` (`bindings/geodesy`).

#![forbid(unsafe_code)]

pub mod body;
pub mod coordinate_text;
pub mod crs;
mod datum;
pub mod file_crs;
pub mod geoid;
pub mod mgrs;
pub mod orientation;
pub mod proj4;
pub mod projection;
pub mod wkt;
