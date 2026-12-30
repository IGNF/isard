# Setup

From a clean machine to the examples running locally.

## The tools

| Tool | Version | Installed by |
|---|---|---|
| Rust | `rust-toolchain.toml` (with clippy, rustfmt and the `wasm32-unknown-unknown` target) | [rustup](https://rustup.rs): it reads the file and installs the rest on the first `cargo` command |
| `wasm-bindgen-cli` | the version of the `wasm-bindgen` crate in `Cargo.lock` | `cargo install wasm-bindgen-cli --version <it>`: the build stops with this command when it is missing |
| Bun | `packageManager` in `package.json` (1.4.2 today) | [bun.sh](https://bun.sh) |
| GitHub CLI (`gh`) | any recent | [cli.github.com](https://cli.github.com): the issues and the pull requests |
| Chrome | Google Chrome or Chromium, for perf and port; the visual tests download theirs (below) | [google.com/chrome](https://www.google.com/chrome/) |
| uv | optional: the examples' Python versions | [astral.sh/uv](https://docs.astral.sh/uv/) |

The version of `wasm-bindgen-cli` to install:

```sh
grep -A1 '^name = "wasm-bindgen"$' Cargo.lock
```

Behind a proxy, `cargo`, `rustup` and `bun` read `HTTPS_PROXY` (and `HTTP_PROXY`); set them in the shell's profile.

## The first build

```sh
git clone git@github.com:IGNF/isard.git      # or https://github.com/IGNF/isard.git, where SSH is blocked (a proxy)
cd isard
bun install
bun run setup:git    # once: the merge driver that merges CHANGELOG.md entry by entry
bun run setup:agents # once, with a code assistant: its folders linked to .agents (AGENTS.md)
bun run build        # the engine (WebGPU), the modules, the package, the demo, the examples
bun run test         # the Rust tests, then the package's
bun run dev          # the demo on http://127.0.0.1:5180, the examples on /examples/
```

Before the first build, an editor shows errors everywhere in the TypeScript: `packages/typescript/src/generated/`
(the classes and types declared in Rust, the modules' bindings) is made by it and is not in git.

The first build compiles wgpu and the crates: several minutes. The next ones only what changed. The server listens on
127.0.0.1, not `localhost`: on the IGN network, `localhost` goes through the proxy. Served locally, the examples of the IGN's
Bâtiments 3D (`batiments-3d`, `batiments-3d-theme`, `find-building`, `measure`, `ortho-roofs`) draw without their
buildings: their bucket allows the documentation site's origin only (CORS), not a local one. See them on the site.

**Access.** The repository and its documentation site are private to the IGNF organization on GitHub: ask for access to
`IGNF/isard` first. A member pushes a branch to `origin` and opens a pull request from it
([A pull request](./pull-request)); no fork is needed.

## Without a browser

The same engine runs natively, and each crate can be played on its own, without a GPU:

```sh
cargo run --release -p isard-native                        # the map in a window (wgpu; --backend metal on a Mac)
cargo run --release -p isard-tools -- draws                # the scene's draw lists and the frame's walk, no GPU
cargo run --release -p isard-tools -- tiles --zoom 15 --pitch 60   # the tiles a camera chooses
cargo run --release -p isard-tools -- inspect <file>       # a tile, a LAS, LAZ or COPC file as the crates read it
```

The native app's options: `cargo run --release -p isard-native -- --help` and
[its README](https://github.com/IGNF/isard/tree/main/apps/native).

The examples need a browser with WebGPU ([WebGPU on the computers](../guide/devices#webgpu-on-the-computers)).

## Chrome for the visual tests

The visual tests draw the examples in a headless Chrome, on the CPU (SwiftShader). The pictures depend on its version,
so they bring their own: the first `bun run test:visual` downloads chrome-headless-shell at the version the checks use
(`TEST_CHROME` in `scripts/shared/chrome.ts`) into `~/.cache/isard-chrome`, about 100 MB, through `https_proxy` behind a
proxy. Nothing to set up.

The other scripts (`bun run perf`, `profile`, `port`, the thumbnails) draw on the GPU or in a window: they take the
installed Google Chrome or Chromium. `CHROME_PATH` overrides both.

Then `bun run test:visual basic` draws one example: see [Visual tests](./visual-tests).

## Everything the checks run

```sh
bun run check                      # build, lint, typecheck, test, test:tools, test:qgis, test:python, docs:check, docs:site
bun run check --visual             # and the visual tests
```

`bun run check` ends with a table of what passed. Before a pull request, it is what the checks will say, but for
three steps they alone run: the fuzz targets compiled, the dependencies' licences and vulnerabilities (cargo-deny), the bill
of materials.

One test at a time: [Debugging, and running one test](./debugging#running-one-test).
