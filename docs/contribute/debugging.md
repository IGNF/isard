# Debugging, and running one test

Where an error shows, how to stop in the code, how to look at one tile or one frame; then how to run a single test
rather than all of them.

## Where an error shows

| What happened | Where it shows |
|---|---|
| The engine has something to say (a layer that does not load, a tile refused) | a warning in the page's console; natively, `warning: …` on the standard error (`isard_system::web::console`, `native::console`) |
| A panic of the Rust in a page or a worker | `RuntimeError: unreachable` in the console, without the panic's message: the stack says where, its functions named in a `PROFILE=1` build. The same case in a Rust test gives the message |
| A panic in a native thread | the task answers an error, `panicked: …`, and the thread goes on |
| A task that fails in a worker | the task's error comes back to the page, which says it in the console, or refuses the promise it was asked through. A worker that dies fails the tasks it had (`packages/typescript/src/decoding/task-pool.ts`) |
| A shader or a call WebGPU refuses | a GPU error in the console; `bindings/engine/README.md` lists the pitfalls met |

## Stopping in the code

- **TypeScript**: the build writes source maps. With `bun run dev`, open an example (`http://127.0.0.1:5180/examples/basic/`)
  and set a breakpoint in the browser's developer tools. The option `workers: false` of `GeoMap.create` runs the workers'
  tasks in the page, where they are easier to follow.
- **Rust**: natively, without a browser. The crates of `crates/` are tested there, so a test of the case is the shortest
  way, under the editor's debugger ([Editors](./editors)). For a whole map, `cargo run -p isard-native`: the same layers
  and the same renderer in a window, its options in `cargo run -p isard-native -- --help`.
- **Rust in the page**: `PROFILE=1 bun run build` keeps the names of the engine's functions, in the stacks of the console
  and in the performance panel ([Profiling](../guide/performance#profiling)).

## Looking at one thing

```sh
cargo run -q -p isard-tools -- inspect <file>              # a lidar, weather or 3D Tiles file as the crates read it
cargo run -q -p isard-tools -- tiles --zoom 15 --pitch 60  # the tiles a camera chooses
cargo run -q -p isard-tools -- draws                       # a scene's draw lists and the frame's passes, no GPU
bun run port basic                                         # after a build: an example drawn on the GPU, a picture and its page's errors
bun run port basic --eval='map.getCamera()'                # and a value of its page, `map` its first map
```

In a running map, `await map.report()` tells what holds it back ([a report](../guide/performance#a-report-of-a-running-map)).

## Running one test

```sh
cargo test -p isard-geodesy mgrs                       # Rust: the tests of a crate whose path holds `mgrs`
cargo test -p isard-geodesy --test proj                # Rust: one file of the crate's tests/
bun test packages/typescript/test/geodesy              # TypeScript: a folder, or a file
bun test packages/typescript/test/geodesy -t MGRS      # TypeScript: the tests whose name holds `MGRS`
bun run test:visual basic                              # visual: an example, its views and its versions
bun run test:visual basic.element                      # visual: one version of it
```

The Rust tests need no build before them. The TypeScript ones read files the build makes (`packages/typescript/src/wasm`, the
`*.api.ts`): `bun run build` once, then again after a change of the Rust they use. The visual tests draw the last build:
`bun run build` before each. Some tests of `isard-layers` are behind its features: `cargo test -p isard-layers --all-features`.
