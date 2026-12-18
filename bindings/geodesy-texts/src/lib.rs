//! The geodesy texts module (`isard_geodesy_texts_bg.wasm`): what the SDK reads and writes as text about positions and
//! CRSs, `isard-geodesy`'s, exposed to JavaScript. Embedded in the package as the geodesy module is, and compiled at
//! the first call that needs it, so that a CRS's first conversion compiles the projections alone. Only the JavaScript
//! boundary is here.
//!
//! - `coordinates`: the coordinates control's text, a position in a CRS, UTM or MGRS (`coordinatesText`…)
//! - `mgrs`: UTM and MGRS, a position written and read (`toMgrs`, `fromMgrs`, `toUtm`…)
//! - `prj`: what a `.prj` (any WKT CRS) says (`readWkt`): the code it names, or the projection of its parameters, which
//!   the SDK makes with the geodesy module
//! - `proj4`: a proj4 definition's parameters (`readProj4`), which `registerCrs` hands the geodesy module and the page
//!   sends to the workers

mod coordinates;
mod mgrs;
mod prj;
mod proj4;
