# Setup

From a clean machine to the examples running locally.

## The tools

| Tool | Version | Installed by |
|---|---|---|
| Rust | `rust-toolchain.toml` (with clippy, rustfmt and the `wasm32-unknown-unknown` target) | [rustup](https://rustup.rs): it reads the file and installs the rest on the first `cargo` command |
| `wasm-bindgen-cli` | the version of the `wasm-bindgen` crate in `Cargo.lock` | `cargo install wasm-bindgen-cli --version <it>`: the build stops with this command when it is missing |
| Bun | the latest | [bun.sh](https://bun.sh) |
| Chrome | Google Chrome or Chromium, for perf and port; the visual tests download theirs (below) | [google.com/chrome](https://www.google.com/chrome/) |
| uv | optional: the examples' Python versions | [astral.sh/uv](https://docs.astral.sh/uv/) |

The version of `wasm-bindgen-cli` to install:

```sh
grep -A1 '^name = "wasm-bindgen"$' Cargo.lock
```

Behind a proxy, `cargo`, `rustup` and `bun` read `HTTPS_PROXY` (and `HTTP_PROXY`); set them in the shell's profile.

## The first build

```sh
git clone git@github.com:IGNF/isard.git
cd isard
bun install
bun run build        # the engine twice (WebGPU, WebGL2), the modules, the package, the demo, the examples
bun run test         # the Rust tests, then the package's
bun run dev          # the demo on http://localhost:5180, the examples on /examples/
```

The first build compiles wgpu and the crates: several minutes. The next ones only what changed.

A browser with WebGPU shows the examples as they are meant; elsewhere the map draws through the WebGL2 fallback.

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
bun run check                      # build, lint, typecheck, test, test:qgis, test:python, docs:check, docs:site
bun run check --visual             # and the visual tests
```

`bun run check` ends with a table of what passed. Before a pull request, it is what the checks will say.
