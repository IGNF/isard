//! The map module (`isard_map_bg.wasm`): the map's layers and time, `isard-map`'s, exposed to JavaScript. Embedded in
//! the package as the geodesy module is, and compiled when the first map is made or the sun's position first asked
//! (`packages/typescript/src/map/module.ts`). Only the JavaScript boundary is here.
//!
//! - `map`: the page's map kept across its engines (`MapModel`): its layers' drawing order, its clock (driven by the
//!   page's frames), its sun
//! - `basemaps`: the sea's color under each basemap and the basemaps' former names (`isard_layers::xyz::basemaps`)
//! - `geoplateforme`: the Géoplateforme's WMTS and WMS layers as tile templates, its raster basemaps
//!   (`isard_layers::xyz::geoplateforme`)
//! - `report`: what `GeoMap.report` recorded, read (`analyseRecording`; `isard_map::report`)
//! - `style`: a style's values read one at a time (`cssColor`, `valueAtZoom`, `zoomStops`, `rampColors`)
//! - `template`: a raster's tile template at one of its times (`isard_layers::xyz::template`)
//! - `time`: a series of steps (`stepsAround`), the sun's position (`sunPosition`, the SDK's own) and the night under it
//! - `widgets`: what the SDK's controls show (`scaleBar`, `lengthLabel`; `isard_widgets`)

mod basemaps;
mod geoplateforme;
mod map;
mod quality;
mod report;
mod style;
mod template;
mod time;
mod widgets;
