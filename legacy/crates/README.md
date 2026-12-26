# What is left of the former base

These two crates are the former base's last, moved here from `crates/` on 2026-11-26 while the target architecture is
built in [`crates/`](../../crates/README.md). They are frozen: fixes only, no new notion; what they still hold moves to
`crates/` when it is ported, and nothing in `crates/` depends on them (`scripts/lint/dependency-rule.ts`).

| Crate | Package | What it does | Browser |
| --- | --- | --- | --- |
| [`renderers/wgpu`](renderers/wgpu/) | `isard-wgpu` | the engine exported to JavaScript, on wgpu (WebGPU): the frame encoded, the layers' page API, picking; built into `isard_webgpu_bg.wasm`, which every map loads | yes |
| [`engine`](engine/) | `isard-engine` | the map without a GPU, which both renderers drive: its layers and the steps of its frame, the calls a host hands the layers' data through | through wgpu |

```mermaid
flowchart TB
  wgpu["<b>renderers/wgpu</b><br/>the renderer: WebGPU, exported to JavaScript"]
  engine["<b>engine</b><br/>the map without a GPU: its layers, its frame's steps"]
  native["<b>apps/native</b><br/>the map in a window, on wgpu or Metal"]
  target["<b>crates/</b><br/>domain: geodesy, map, layers, analysis, services, widgets<br/>technique: graphic-engine, data<br/>systems: rhi, system"]
  native --> wgpu
  native --> engine
  wgpu --> engine
  wgpu --> target
  engine --> target
  native --> target
```

The rest is in `crates/`: what each layer holds and draws ([`isard-layers`](../../crates/domain/layers/)), the camera
([`isard-map`](../../crates/domain/map/)), the materials and their WGSL
([`isard-graphic-engine`](../../crates/technique/graphic-engine/)). The WebAssembly modules loaded apart, by the page or
by its workers, are the crates of [`bindings/`](../../bindings/README.md). Where to start for a given change:
[`crates/README.md`](../../crates/README.md); how the page and the engine work together:
[the architecture](../../docs/architecture.md).

## Rules the crates follow

- `engine` depends on no GPU, `renderers/wgpu` is the only crate here that does; nothing depends on it but the native
  application (`apps/native`). What needs neither the GPU nor the browser goes into `crates/`.
- Every crate in Cargo's layout (`scripts/lint/crate-layout.ts`): `src/` the code, each module's unit tests inline at the end
  of its file (`scripts/lint/inline-tests.ts`), so that a trade's folder holds its tests; `tests/` the tests through the
  public API, those reading the repository's shared fixtures among them; `benches/`; `data/` the crate's own data and
  fixtures. No data file in `src/`.
- In `renderers/wgpu`, a render module's JavaScript bindings (its `#[wasm_bindgen] impl Engine` block) go in its own
  `bindings.rs` once the module is a folder (`render/layers/vectors/`, `render/layers/tiles3d/`…); the shaders are the
  engine's, one source for every renderer (`crates/technique/graphic-engine/src/shaders/`, the shared WGSL such as
  `view.wgsl` prepended by `isard_graphic_engine::shaders`), the uniforms a `#[repr(C)]` struct written whole. `Engine`'s own methods are grouped by concern in `engine/` (`camera`, `settings`, `frame`, `pick`, `scene`…),
  `engine.rs` keeping the struct, its constructor and its layers. A module is `foo.rs` next to its `foo/` folder, never a `mod.rs`.
- Visibility says who reads an item: `pub(super)` its parent module only (the parts of a folder), `pub(crate)` the
  rest of the crate, `pub` what leaves it (the API exported to JavaScript, the library crates' items).
- Errors are `Result<_, String>` inside the crates, a `JsValue` at the boundary with JavaScript (`#[wasm_bindgen]`
  methods); a layer that cannot load says so in the console (`js::warn`, `js::error`) rather than failing the frame.
- Anything read from the network is checked before it is used or allocated: a malformed tile or file is an error,
  never a panic (the decoders are fuzzed, see [`fuzz/`](../../fuzz/README.md)).
- f64 on the CPU, f32 relative to the camera on the GPU: centimetres at any zoom.
- Every `unsafe` block says why it is sound in a `// SAFETY:` comment.

## Commands

```sh
cargo test                                   # every crate, natively
cargo test -p isard-layers                   # one crate
cargo bench -p isard-graphic-engine --bench shapes   # benchmarks: a network's pieces, fills (each crate has its own)
cargo clippy --all-targets -- -D warnings    # as the CI runs it (bun run lint runs the wasm targets too)
cargo clippy -p isard-wgpu --target wasm32-unknown-unknown -- -D warnings   # the engine
bun run build                                # the modules, their bindings, the package
```

The toolchain is pinned by `rust-toolchain.toml` (rustup installs it with the `wasm32-unknown-unknown` target);
`wasm-bindgen-cli` must be the version of the `wasm-bindgen` crate in `Cargo.lock`. See
[Develop and release](../../docs/guide/develop.md).
