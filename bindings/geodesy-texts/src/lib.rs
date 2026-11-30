//! The geodesy texts module (`isard_geodesy_texts_bg.wasm`): what the SDK reads and writes as text about positions and
//! CRSs, `isard-geodesy`'s, exposed to JavaScript. Embedded in the package as the geodesy module is, and compiled at
//! the first call that needs it, so that a CRS's first conversion compiles the projections alone. Only the JavaScript
//! boundary is here.
//!
//! - `mgrs`: UTM and MGRS, a position written and read (`toMgrs`, `fromMgrs`, `toUtm`…)
//! - `prj`: what a `.prj` (any WKT CRS) says (`readWkt`): the code it names, or the projection of its parameters, which
//!   the SDK makes with the geodesy module

mod mgrs;
mod prj;
