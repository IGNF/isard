//! The public API as the libraries built over the engine show it (the TypeScript SDK, its Python wrapper): its
//! options, their defaults and documentation, the engine's calls behind each. Declared here, in Rust, once: wasm-facade
//! (`bun run api`, configured by `wasm-facade.toml`) reads these items and their `isard_api` attributes, wherever they are in
//! the workspace, into `scripts/build/api.json`, from which isard's targets (scripts/build/api) write the TypeScript
//! and the Python. The attributes are inert in every build
//! (`cfg_attr(isard_api, …)`, a cfg never set): they cost nothing to compile and keep this crate pure.
//!
//! The vocabulary of an `api(…)` attribute:
//!
//! - on a feature layer's class (an `impl` block never compiled, `#[cfg(isard_api)]`, its attribute bare): `class`,
//!   `deps` (what its constructor takes first, `"map: GeoMap"`: TypeScript types, their modules in `wasm-facade.toml`'s
//!   `[imports]`), `options` (the struct of the map's method's options), `style` (the struct of its style), `method`
//!   (the map's method adding it), `rows` (the geometry its data is read as, and the converter giving the engine's
//!   arrays), `engine_add` and `engine_set` (the engine's calls adding and replacing its geometry, their arguments bound
//!   by name to what the converter gives)
//! - on a layer's options: `options` (a declaration without other keys)
//! - on a field: `ts` (its TypeScript type when its Rust type does not say it), `default` (a TypeScript literal),
//!   `slot` (where a styled value goes in a feature's style: 0 color, 1 second color, 2 size, 3 second size),
//!   `engine` and `convert` (an engine call made with the value, through a named converter), `option` (an option of
//!   the layer's creation, kept by the layer, not part of its style), `flatten` (the fields of another declared struct,
//!   as TypeScript's `extends`)
//! - on a layer's style: `style` (a declaration without other keys); on the style every feature layer shares:
//!   `defaults` (the name of its defaults' constant)
//! - on an enum: `rename_all = "lowercase"` (its variants' names as TypeScript strings)

pub mod features;
pub mod settings;
pub mod types;
