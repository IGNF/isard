# From Rust to WebAssembly

How the Rust crates become the modules the browser loads, and how a Rust function becomes callable from TypeScript.
The geodesy module (`crates/geodesy`, its built-in CRSs) serves as the example throughout: it is the smallest one.

## The build, three tools in a row

`bun run build` (`scripts/build/build.ts`) goes through its list of modules (`MODULES`) and runs, for each:

```sh
cargo build -p isard-geodesy --features module --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir packages/typescript/src/wasm --out-name isard_geodesy target/wasm32-unknown-unknown/release/isard_geodesy.wasm
wasm-opt -O3 … packages/typescript/src/wasm/isard_geodesy_bg.wasm
```

1. **Cargo** compiles the crate for the `wasm32-unknown-unknown` target (installed by `rust-toolchain.toml`). The
   crate declares `crate-type = ["cdylib", "rlib"]`: `cdylib` gives the `.wasm` file, `rlib` lets the other crates
   (the engine, the command line, the native app) use the same code as an ordinary Rust library.
2. **wasm-bindgen** reads what the code marks `#[wasm_bindgen]` and writes three files in `packages/typescript/src/wasm/`:
   - `isard_geodesy_bg.wasm`, the module;
   - `isard_geodesy.js`, the glue that turns strings, arrays and objects into what the module takes;
   - `isard_geodesy.d.ts`, their TypeScript types.

   Its version must be the `wasm-bindgen` crate's in `Cargo.lock`, or the module does not load: the build checks it
   and prints the install command ([Setup](./setup)).
3. **wasm-opt** (binaryen) makes the module about a third smaller and drops its debug sections.

`wasm32-unknown-unknown` is a target triple, `architecture-vendor-system` (a Mac is `aarch64-apple-darwin`):

- `wasm32`: WebAssembly with 32-bit memory addresses, so 4 GB of memory at most;
- `unknown` vendor: none in particular;
- `unknown` system: none. The module has no files, no network, no console and no clock of its own: what it needs from
  outside, it imports as JavaScript functions, and wasm-bindgen writes that bridge. The engine gets the clock, the
  network and the images from its host (the `Host` trait, `crates/engine/src/host.rs`): the page on the web, the
  window natively.

Other targets exist for other hosts, such as `wasm32-wasip1` (WASI, a system interface for WebAssembly outside the
browser); a web page with wasm-bindgen takes `wasm32-unknown-unknown`.

These files are written by the build and not committed: run `bun run build` once after a clone, and again after
changing a crate's exported functions.

## One crate, several modules

A crate's WebAssembly exports sit behind a Cargo feature, so that the Rust users of the crate do not compile them:

```rust
// crates/geodesy/src/lib.rs
#[cfg(feature = "module")]
mod module;
```

A feature can also make a second module from the same crate. The engine (`crates/renderers/wgpu`) is built twice:
`isard_webgpu`, and `isard_webgl2` with `--features webgl`. The 3D Tiles crate gives `isard_tiles3d` and, with its
Draco, Basis or SOG decoders, a module for each, loaded only with the first tile that needs it. Each module has a size
budget (`scripts/build/size.ts`), and the build fails past it.

## Making a function callable from TypeScript

`pub` is not enough: a function is exported when it carries `#[wasm_bindgen]`. From `crates/geodesy/src/module.rs`:

```rust
use wasm_bindgen::prelude::*;

/// The EPSG code of a CRS name
#[wasm_bindgen(js_name = epsgCode)]
pub fn epsg_code(name: &str) -> Option<u32> { … }

/// A CRS's conversions between longitudes and latitudes and its coordinates
#[wasm_bindgen]
pub struct Converter { crs: Crs }

#[wasm_bindgen]
impl Converter {
    /// A built-in CRS by EPSG code
    pub fn epsg(code: u32) -> Option<Self> { … }

    /// Longitudes and latitudes (pairs) to the CRS's coordinates, in place
    #[wasm_bindgen(js_name = forwardMany)]
    pub fn forward_many(&self, points: &mut [f64]) { … }
}
```

wasm-bindgen writes, in `isard_geodesy.d.ts`:

```ts
export function epsgCode(name: string): number | undefined;
export class Converter {
  free(): void;
  static epsg(code: number): Converter | undefined;
  forwardMany(points: Float64Array): void;
}
```

- A free function becomes an exported function; `js_name` gives it its camelCase name.
- A struct becomes a class. JavaScript holds a pointer into the module's memory, and `free()` releases it (the map
  frees its engine in `destroy`).
- A method of the struct is exported only inside an `impl` block marked `#[wasm_bindgen]`. Without `self` it is a
  static method (`Converter.epsg(2154)`), with `&self` or `&mut self` a method of the instance.
- The fields stay private unless marked `pub`; the structs exported here keep them private and expose methods.
- Doc comments (`///`) are copied into the bindings as JSDoc, and count in the `bindings` size budget.

## What crosses the boundary

| Rust | TypeScript | What happens |
|---|---|---|
| `f64`, `u32`, `bool`… | `number`, `boolean` | passed as they are |
| `&str`, `String` | `string` | copied, encoded as UTF-8 |
| `&[f64]`, `&mut [f64]`, `Vec<f32>`… | `Float64Array`, `Float32Array`… | copied into the module's memory; a `&mut` slice is copied back after the call |
| `Option<T>` | `T \| undefined` | |
| `Result<T, JsValue>` | `T`, or a thrown error | |
| a `#[wasm_bindgen]` struct | its class | a pointer, freed by `free()` |
| `JsValue`, `js_sys::Function`, `web_sys::HtmlCanvasElement`… | any value, a function, a canvas | a reference to the JavaScript object |
| `async fn` | `Promise` | through `wasm-bindgen-futures` |

The engine's constructor uses the last rows: `Engine::create` (`crates/renderers/wgpu/src/engine.rs`) is an `async fn`
that takes the canvas and a `redraw` callback and returns a `Promise<Engine>`.

A call across the boundary costs little; the copies cost per byte. A path that converts many points makes one call per
array instead of one per point: the SDK's projections call `forwardMany` on chunks of 32,768 points. For a single point,
`Converter::forward` writes its two numbers to a fixed place in the module's memory (`out()`), which the page reads
without an allocation.

## Loading the module in the SDK

The SDK never exposes the generated bindings: a TypeScript module of the trade loads them and wraps them, and the public
API calls that wrapper.

- **The geodesy module** is embedded in the package as base64 and compiled the first time a CRS needs it, so the calls
  stay synchronous (`packages/typescript/src/geodesy/module.ts`, `initSync`). The workers get the page's compiled module
  in a message instead of compiling their own.
- **The engine** is fetched and compiled once per page, the WebGPU build or the WebGL2 one depending on the browser
  (`packages/typescript/src/engine-loader.ts`).
- **The workers' modules** (point clouds, 3D Tiles, vector tiles, grids) are loaded by the workers, with the first
  piece of data that needs them.

`packages/typescript/src/geodesy/crs.ts` is the wrapper for the CRSs: `forwardMany(crs, points)` cuts the points into
chunks and calls the module's `forwardMany` on each.

## Adding a function

1. Write it in the crate's exported module (`module.rs` for geodesy), in a `#[wasm_bindgen]` block, with a camelCase
   `js_name`. Keep the computation in the crate's ordinary Rust code, where the native users and the tests reach it;
   the exported function only converts its arguments.
2. `bun run build`: the `.d.ts` shows the new function.
3. Call it from the trade's TypeScript wrapper, then add it to the public API if the applications need it, with its
   documentation ([Develop and release](../guide/develop)).
4. Read the sizes' table at the end of the build: the module and its bindings grew, and must stay under their budgets.
