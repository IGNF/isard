# wasm-facade (crate)

The extractor of wasm-facade: the public API declared in a Cargo workspace (structs, enums, functions and wasm-bindgen
`impl` blocks carrying an inert `#[cfg_attr(<cfg>, api(…))]`) read with `syn` into a JSON file, its format
`data/api.schema.json` (schema 1). `wasm-facade extract [--check] [--config <json>]`, run by the `wasm-facade` package's CLI
(`packages/wasm-facade`), which writes the bindings from that file. No project is known here: the cfg, the attribute,
the exported classes, the keys naming calls, the members read and the file written are its configuration.
