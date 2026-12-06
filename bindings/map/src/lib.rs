//! The map module (`isard_map_bg.wasm`): the map's layers and time, `isard-map`'s, exposed to JavaScript. Embedded in
//! the package as the geodesy module is, and compiled when the first map is made or the sun's position first asked
//! (`packages/typescript/src/map/module.ts`). Only the JavaScript boundary is here.
//!
//! - `description`: what changes from one description of the map to the next (`descriptionChanges`, `map.setSpec`)
//! - `map`: the page's map kept across its engines (`MapModel`): its layers' drawing order, its clock (driven by the
//!   page's frames), its sun
//! - `time`: a series of steps (`stepsAround`), the sun's position (`sunPosition`, the SDK's own) and the night under it

mod description;
mod map;
mod time;
