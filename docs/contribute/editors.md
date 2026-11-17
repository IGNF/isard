# Editors

Open the repository's root folder (`isard/`) in the editor, not one of its subfolders such as `crates/engine-wgpu` or
`packages/typescript`. The Rust and the TypeScript are each one workspace declared at the root (`Cargo.toml`,
`package.json`), with their settings beside them (`rust-toolchain.toml`, `biome.json`, `tsconfig.base.json`,
`.vscode/`): opened from a subfolder, the editor finds none of them and reports errors that are not there.

## The engine is WebAssembly only

`crates/engine-wgpu` compiles for `wasm32` only: for any other target it is an empty crate (`#![cfg(target_arch =
"wasm32")]`), so that the native checks do not build wgpu. An editor that analyses the code for your machine sees no
engine: no completion, no go-to-definition in `crates/engine-wgpu`. Point its Rust analysis at
`wasm32-unknown-unknown`. The other crates read the same either way.

Tests run from the terminal: `cargo test -p isard-geo`, `cargo test -p isard-tiles3d`. An editor's "run test" buttons
would build them for `wasm32` too.

## VS Code

The repository's `.vscode/` holds the settings and recommends the extensions; VS Code offers to install them when the
folder opens.

- **rust-analyzer**: Rust, analysed for `wasm32-unknown-unknown` (`rust-analyzer.cargo.target`), checked with clippy
  as `bun run lint` does.
- **Biome**: formats and lints TypeScript and JSON on save, from `biome.json`. No Prettier and no ESLint.
- **WGSL**: the shaders (`*.wgsl`, beside the Rust that draws them).
- **Even Better TOML**: `Cargo.toml` and the toolchain file.
- **Bun**: runs and debugs `bun test`.

## RustRover

- Open the root; RustRover reads `rust-toolchain.toml` and the workspace's crates.
- Set the Rust analysis target to `wasm32-unknown-unknown` in the project's Rust settings, so that the engine is read.
- Install the Biome plugin from the Marketplace, and set it as the formatter of TypeScript and JSON (on save), in
  place of Prettier.
- rustfmt formats the Rust from `rustfmt.toml`: turn on "Use rustfmt instead of the built-in formatter".

## Before committing, whatever the editor

```sh
bun run format       # Biome and rustfmt, written
bun run lint         # what the checks run: Biome, rustfmt, clippy (native and wasm), warnings as errors
```
