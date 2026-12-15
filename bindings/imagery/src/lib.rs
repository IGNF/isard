//! The imagery module (`isard_imagery_bg.wasm`): what the SDK's imagery asks of `isard-layers::imagery` on the page,
//! exposed to JavaScript. Embedded in the package as the map module is, and compiled at the first call that needs it
//! (`packages/typescript/src/imagery/module.ts`), so that the map module, compiled with the first map, carries neither
//! the KLV reader nor the JSON its packets cross as. Only the JavaScript boundary is here.
//!
//! - `klv`: a drone video's metadata read, its cameras (`parseKlv`, `klvCamera`, `klvCameraAt`:
//!   `isard_layers::imagery::klv`)
//! - `panoramas`: the walk from panorama to panorama (`isard_layers::imagery::panoramas`)

mod klv;
mod panoramas;
