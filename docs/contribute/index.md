# A first change

This page is enough to make a first change in isard. It is written for a developer who knows JavaScript and three.js,
and little Rust. The other pages are opened when a task needs them: they are listed [at the end](#where-to-go-next).

## What isard is made of

isard is a map engine in two halves.

- **The Rust half** holds the camera and the layers, chooses the tiles, reads the formats and draws through WebGPU. It is
  compiled to WebAssembly for the page. The same code also runs without a browser, in a native window.
- **The TypeScript half** is the npm package `isard`. It holds what belongs to the page: the canvas, the mouse, the
  workers, and the API an application calls.

There is no three.js inside, but an application can draw its own three.js scene in the map
([custom layers](../layers/custom.md)).

## Five words

| Word | What it means here |
|---|---|
| **engine** | The Rust object behind a map. `GeoMap`, in TypeScript, creates one and calls it. (The crate `graphic-engine` is only its part that draws.) |
| **layer handle** | What `map.addCircles(…)` returns: a small TypeScript object with the number of the layer in the engine. The layer itself is in Rust. |
| **draw list** | What a layer prepares for a frame: what to draw, with which material and which buffers. The renderer goes through these lists as three.js goes through a scene. |
| **task** | Work done in a worker, such as downloading and decoding a 3D tile. The engine asks for it, the page sends it to a worker, and a later frame uses the result. |
| **trade** | A field of work: `lidar`, `city`, `cartography`… Its folder has the same name in the TypeScript, in its tests and in the engine's exports. |

To read the Rust: a crate is a package, a `trait` is an interface, `foo.rs` and the folder `foo/` are the same module, and
the unit tests are at the end of the file they test.

## Where things are

| Folder | What it holds |
|---|---|
| `packages/typescript/src/<trade>/` | the page's side of a trade; its tests are in `packages/typescript/test/<trade>/` |
| `packages/typescript/src/generated/` | the classes and types that the build writes from the Rust files named `api.rs`; not in git, never edited |
| `bindings/engine/src/<trade>` | the engine's functions that TypeScript calls |
| `crates/domain/` | what to show, without a GPU: the projections, the camera, the layers |
| `crates/technique/` | how to draw it: the formats, the geometry, the renderer, the shaders (WGSL) |
| `crates/systems/` | the access to the GPU, the network and the browser |
| `examples/` | one page per example |

## Build and test

You need [Rust](https://rustup.rs), [Bun](https://bun.sh) and Chrome. Access, proxies and versions: [Setup](./setup.md).

```sh
git clone git@github.com:IGNF/isard.git
cd isard
bun install
bun run setup:git           # once: lets git merge CHANGELOG.md entry by entry
bun run dev                 # builds, then serves http://127.0.0.1:5180/examples/ and follows your changes
```

The first start takes about ten minutes: every crate is compiled. After that, a change is on the page in some ten
seconds: reload it. `dev` is enough for everything on this page, the tests included.

The build needs `wasm-bindgen-cli`. If it is missing or has another version, the build stops at its start and prints the
command that installs the right one.

| Command | What it does | On GitHub's machines |
|---|---|---|
| `bun run dev` | builds quickly, serves the demo and the examples on http://127.0.0.1:5180, and builds again only what each change reaches (reload the page) | |
| `bun run build` | makes what ships; needed before a measure or a release | 9 to 17 min |
| `bun run test` | every Rust and TypeScript test | 12 min |
| `bun run lint` | format, lints, the repository's own rules | 2 min |
| `bun run typecheck` | TypeScript's types | 1 min |

These times were read on 31 December 2026, with the dependencies already compiled. A first build compiles them too. A
later one compiles only the crates that changed and those that use them, but optimizes every WebAssembly module and
bundles everything again.

While you work, run one test rather than all of them:

```sh
cargo test -p isard-geodesy mgrs                                    # Rust: needs no build before
bun test packages/typescript/test/data/circle-layer.test.ts         # TypeScript: needs one build before (`dev`'s is)
```

## One change, followed to the screen

Circles have a sharp edge. We make the edge soft by default, and follow the value until it reaches a pixel. Leave
`bun run dev` running in another terminal.

**1. The declaration.** In `crates/domain/layers/src/feature_layers/api.rs`, find `pub blur` in `CircleStyle`:

```rust
#[api(default = "0", engine = "setCircleBlur")]
pub blur: f64,
```

Write `default = "0.5"`. This file is never compiled: a generator reads it to write the public API.

**2. The generated class.** `dev` generates it again as you save; without `dev`, run `bun run api`. In
`packages/typescript/src/generated/data/features.ts`, the function `circleStyle` now has `blur: 0.5`, and
`CircleLayer.applyExtra` calls `engine.setCircleBlur(id, this.style.blur)`.

**3. The page's side.** The generated classes of these layers extend `FeatureLayerBase`, written by hand in
`packages/typescript/src/data/features.ts`. Its method `sendStyle` sends the style to the engine and calls `applyExtra`.

**4. The way into Rust.** `setCircleBlur` is the function `set_circle_blur` of
`bindings/engine/src/data/features/circles.rs`. It finds the layer by its number and sets its field `blur`.

**5. The layer.** `CircleLayer` is in `crates/domain/layers/src/feature_layers/circles.rs`. For each frame drawn, `prepare` finds
the circles in view, adds them to its draw list and writes `blur` in the buffer the shader reads.

**6. The shader.** In `crates/technique/graphic-engine/src/shaders/layers/features/circles.wgsl`, `circle_blur` reads the
value, and `fragment` computes the opacity of the edge from it with `smoothstep`.

**See it.** Open `http://127.0.0.1:5180/examples/geopackage/`, or reload it: the red circles of the forts look smaller, and
their thin white ring is gone. Both are in the edge, which now fades out.

**Test it.** Run the test of `circle-layer.test.ts` above. "sharp by default" fails, because it expects 0. For a change you
keep, you would update this test, the default in the comment above `blur`, and `docs/layers/features.md`.

**Undo it:**

```sh
git restore crates/domain/layers/src/feature_layers/api.rs scripts/build/api.json
bun run api
```

With `dev` running, reload the page: the circles are sharp again.

`scripts/build/api.json` is what the generator read. It is in git so that a review shows each change of the public API.

Many changes touch only one of these steps: a drawing defect is often in the shader or in `prepare`, a wrong option in
steps 1 to 4.

## Propose a change

[CONTRIBUTING.md](https://github.com/IGNF/isard/blob/main/CONTRIBUTING.md) has the way from a branch to `main`: what
comes with a change, the checks to run, what the review looks at. It is the only other page to read before a first pull
request.

## Where to go next

Open these pages when the task asks for them.

| You want to… | Open |
|---|---|
| find the Rust files for a task (a projection, a raster format, the labels, a new layer…) | [crates/README.md, "Where to start"](https://github.com/IGNF/isard/blob/main/crates/README.md#where-to-start) |
| follow a tile from its request to the screen, for each kind of layer | [The life of a tile](./tile.md) |
| find every file of a subject, in both languages | [Trades, by subject](./domain.md#by-subject) |
| add an option to a layer | [Adding an option](../guide/develop.md#adding-an-option-to-a-layer), then [the API generated from Rust](./generated-api.md) |
| add a file, a folder or a dependency between trades | [the rules of the trades](./domain.md#the-rules) |
| change a projection or the geoid | [Changing the geodesy](./geodesy.md) |
| find why something fails, stop in the code | [Debugging](./debugging.md) |
| change what an example shows, or read a failed picture | [Visual tests](./visual-tests.md) |
| make something faster, or check that it is not slower | [Performance](../guide/performance.md) |
| set up VS Code or RustRover | [Editors](./editors.md) |
| add an example, make a release | [Develop and release](../guide/develop.md) |

Two pages are reference, to search rather than to read through: [Architecture](../architecture.md) says how the parts talk to
each other, and [the architecture decisions](./decisions.md) say why it is built this way, what Rust costs included.
