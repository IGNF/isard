//! The geodesy module (`isard_geodesy_bg.wasm`): `isard-geodesy` exposed to the SDK, so that the page, its workers,
//! the engine and the command line compute the Earth once. Embedded in the package and compiled when a CRS first needs
//! it, the calls then synchronous. Only the JavaScript boundary is here: every computation is `isard-geodesy`'s.
//!
//! - `crs`: the SDK's built-in CRSs (`packages/typescript/src/geodesy/crs.ts`), a point at a time (its two numbers left
//!   in `out`, no allocation) or an array of points converted in place; a `.prj`'s CRS
//! - `mgrs`: UTM and MGRS, the functions `bun run api` writes into the SDK (`geodesy/geodesy.api.ts`)
//!
//! The coordinate grids drawn with these projections are a module of their own (`bindings/coordinate-grids`), fetched
//! with the first grid.

mod crs;
mod mgrs;
