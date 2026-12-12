# Editors

Open the repository's root folder (`isard/`) in the editor, not one of its subfolders such as `legacy/crates/renderers/wgpu` or
`packages/typescript`. The Rust and the TypeScript are each one workspace declared at the root (`Cargo.toml`,
`package.json`), with their settings beside them (`rust-toolchain.toml`, `biome.json`, `tsconfig.base.json`,
`.vscode/`, `.idea/`): opened from a subfolder, the editor finds none of them and reports errors that are not there.

## The engine is built two ways

`legacy/crates/renderers/wgpu` compiles for `wasm32` (the page's engine) and natively (Vulkan, Metal or DirectX 12), and
parts of it exist for one only: the browser's adapter (`js.rs`, the immersive sessions, the page's custom layers)
under `#[cfg(target_arch = "wasm32")]`, the native host (`engine/native.rs`, `isard_engine::host::native`) for the
others. `legacy/crates/engine` is cut the same way (`host::web`, `host::native`), and
`isard-metal`'s device and `apps/native`'s Metal mode build on Apple's systems only. An editor analyses the code for
one target: what is `cfg`'d out for it shows no completion and no go-to-definition. The repository's settings point
the Rust analysis at `wasm32-unknown-unknown`, the page's engine; to work on `apps/native`, `legacy/crates/renderers/metal`
or the native host, set it back to your machine's target. The other crates read the same either way.

The repository holds two Cargo workspaces: the root `Cargo.toml` (the crates) and `fuzz/Cargo.toml` (the fuzz targets,
a workspace of their own, on nightly through `fuzz/rust-toolchain.toml`). An editor that does not find the first one
on its own is pointed at it; the second only matters to work on the fuzz targets.

Tests run from the terminal: `cargo test -p isard-core`, `cargo test -p isard-layers --all-features`. An editor's "run test" buttons
would build them for the analysis target, `wasm32` with the repository's settings.

## VS Code

The repository's `.vscode/` holds the settings and recommends the extensions; VS Code offers to install them when the
folder opens.

- **rust-analyzer**: Rust, analysed for `wasm32-unknown-unknown` (`rust-analyzer.cargo.target`), checked with clippy
  as `bun run lint` does. It finds the root `Cargo.toml` by itself; the fuzz targets are read once `fuzz/Cargo.toml`
  is listed with it in `rust-analyzer.linkedProjects` (both: the list replaces the discovery).
- **Biome**: formats and lints TypeScript and JSON on save, from `biome.json`. No Prettier and no ESLint.
- **WGSL**: the shaders (`*.wgsl`, in `crates/technique/graphic-engine/src/shaders/`: one source for every renderer).
- **Even Better TOML**: `Cargo.toml` and the toolchain file.
- **Bun**: runs and debugs `bun test`.

## RustRover

- Open the root. When RustRover does not find the crates (no Cargo tool window, `.rs` files not analysed), attach
  the workspace: right-click the root `Cargo.toml` › "Attach Cargo project"; `fuzz/Cargo.toml` the same way for the
  fuzz targets. It reads `rust-toolchain.toml` and installs the toolchain.
- Set the Rust analysis target to `wasm32-unknown-unknown` in the project's Rust settings, so that the page's engine
  is read (the machine's target for the native app and `isard-metal`).
- Install the Biome plugin from the Marketplace. The repository's `.idea/biome.xml` turns on its format and import
  sorting on save, for TypeScript and JSON, from `biome.json`; "Run Biome format" and "Run Biome sort import" show
  checked in Settings › Tools › Actions on Save. No Prettier and no ESLint.
- rustfmt formats the Rust on save, from `rustfmt.toml`, as `cargo fmt` does. These settings stay in each machine's
  `.idea/workspace.xml`, so set them once:
  - Settings › Rust › Rustfmt: turn on "Use rustfmt instead of the built-in formatter".
  - Settings › Tools › Actions on Save: turn on "Reformat code", with its file types narrowed to Rust files only (the
    built-in formatter would otherwise pass over the TypeScript after Biome), on the whole file.
- rustfmt keeps a single blank line where it is (it only merges several into one): a stray one is removed by hand.

## Before committing, whatever the editor

```sh
bun run format       # Biome and rustfmt, written
bun run lint         # what the checks run: Biome, rustfmt, clippy (native and wasm, every feature), warnings as errors
```
