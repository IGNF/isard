//! The geodesy module (`isard_geodesy_bg.wasm`): `isard-geodesy` exposed to the SDK, so that the page, its workers,
//! the engine and the command line compute the Earth once. Embedded in the package and compiled when a CRS first needs
//! it, the calls then synchronous. Only the JavaScript boundary is here: every computation is `isard-geodesy`'s.
//!
//! - `crs`: the SDK's CRSs (the class `Crs`, `getCrs`, `registerCrs`, generated in `geodesy/geodesy.api.ts`), a point
//!   at a time (its two numbers left in `out`, no allocation) or an array of points converted in place; the names the
//!   page registers, the parameters of their proj4 definitions sent to the workers
//! - `ecef`: an earth-centred, earth-fixed position's longitude and latitude (`ecefToLonLat`)
//!
//! What the SDK reads and writes as text, MGRS positions, `.prj` files and proj4 definitions (read into the parameters
//! `registerCrs` takes), is a module of its own
//! (`bindings/geodesy-texts`), compiled at its first use, so that a CRS's first conversion compiles only the
//! projections; the coordinate grids too (`bindings/coordinate-grids`), fetched with the first grid.

mod crs;
mod ecef;
