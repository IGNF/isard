//! The imagery module (`isard_imagery_bg.wasm`): what the SDK's imagery asks of `isard-layers::imagery` on the page,
//! exposed to JavaScript. Embedded in the package as the map module is, and compiled at the first call that needs it
//! (`packages/typescript/src/imagery/module.ts`), so that the map module, compiled with the first map, carries neither
//! the KLV reader nor the JSON its packets cross as. Only the JavaScript boundary is here.
//!
//! - `klv`: a drone video's metadata read, its cameras (`parseKlv`, `klvCamera`, `klvCameraAt`:
//!   `isard_layers::imagery::klv`)
//! - `read`: a calibrated panorama set's files read, a 360° photo's camera (`isard_layers::imagery::read`)
//! - `photo`: a photo standing where it was taken made into a glTF binary (`isard_layers::imagery::photo`)
//! - `panoramas`: the walk from panorama to panorama (`isard_layers::imagery::panoramas`)
//! - `panoramax`: Panoramax's photos and sequences read from its STAC API (`isard_layers::imagery::panoramax`)

mod klv;
mod panoramas;
mod panoramax;
mod photo;
mod read;
