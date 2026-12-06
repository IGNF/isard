//! The map module (`isard_map_bg.wasm`): the map's layers and time, `isard-map`'s, exposed to JavaScript. Embedded in
//! the package as the geodesy module is, and compiled when the first map is made or the sun's position first asked
//! (`packages/typescript/src/map/module.ts`). Only the JavaScript boundary is here.
//!
//! - `layers`: the drawing order of the page's layers, kept across its engines (`MapLayers`)
//! - `time`: the map's clock (`Clock`, driven by the page's frames), a series of steps (`stepsAround`), the sun's
//!   position (`sunPosition`, the SDK's own) and the night under it

mod layers;
mod time;
