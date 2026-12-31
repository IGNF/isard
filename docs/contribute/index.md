# Joining isard

What a developer new to the repository needs, in the order to read it. The rest of the site says what isard does;
these pages say how to work on it.

1. **[Setup](./setup)**: the tools, the first build, the examples running on your machine.
2. **[Editors](./editors)**: VS Code and RustRover set up for the two halves, Rust and TypeScript.
3. **[Architecture](../architecture)**, then [Develop and release](../guide/develop): how the parts work together and
   talk, the layout of the repository, a layer from end to end.
4. **[Trades, and where their code lives](./domain)**: the rules the repository is cut by (crates by layer, folders
   by trade, the base, the dependencies between trades) and why each one; then, for geodesy, projections, orientation,
   the camera, labels and the rest, the files that compute, draw and expose each. **[Changing the geodesy](./geodesy)**:
   the projections and the geoid for a geodesist, their acceptance test against PROJ. **[The host contract
   (draft)](./host-contract)**: what a renderer or a host's own 3D engine implements to draw isard's scene.
   **[The API generated from Rust](./generated-api)**: what wasm-facade writes, from what, and how to do without it.
   **[the architecture decisions](./decisions)**: the crates, the shared notions, the rules that go with them.
5. **[Debugging, and running one test](./debugging)**: where an error shows, how to stop in the code.
6. **[Visual tests](./visual-tests)**: how the examples are drawn and compared, reading a failure, updating a picture.
7. **[A pull request](./pull-request)**: from a branch to `main`, the checks, the review.

## What to know first

- **Two halves.** A Rust core compiled to WebAssembly for the page and natively for an application (`crates/`: the
  map, its layers and the renderer over a backend, wgpu or Metal, tested natively; `bindings/engine`: the page's
  engine) and a TypeScript package (`packages/typescript`: the API, the page's events, the workers). A feature usually
  crosses both.
- **WebGPU only, on the web.** For the page, the engine is built from the Rust and WGSL through WebGPU. A change of
  the drawing is checked against `main` (`bun run port`); natively, the renderers' tests compare wgpu's and Metal's
  pictures of the same scenes (`cargo test`).
- **Performance is a requirement.** A change of the drawing, the workers or the data path is measured before and after
  (`bun run perf`), and the build fails when a module grows past its size budget.
- **Every example up to four times.** TypeScript, React, Python and a web component. The visual tests compare the Python
  and web component versions with the TypeScript one's picture; the React version is only compiled: open it after a
  change of its example.
- **`main` is always releasable.** Changes reach it through pull requests whose checks pass; raising the version is
  the release.
