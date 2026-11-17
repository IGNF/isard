# Setup

From a clean machine to the examples running locally.

## The tools

| Tool | Version | Installed by |
|---|---|---|
| Rust | `rust-toolchain.toml` (with clippy, rustfmt and the `wasm32-unknown-unknown` target) | [rustup](https://rustup.rs): it reads the file and installs the rest on the first `cargo` command |
| `wasm-bindgen-cli` | the version of the `wasm-bindgen` crate in `Cargo.lock` | `cargo install wasm-bindgen-cli --version <it>`: the build stops with this command when it is missing |
| Bun | the latest | [bun.sh](https://bun.sh) |
| Chrome | the visual tests' headless shell (below) | `bunx @puppeteer/browsers` |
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

The visual tests draw the examples in a headless Chrome, on the CPU (SwiftShader). The pictures depend on its version:
install the one the checks use, from `.github/workflows/checks.yml`.

```sh
bunx @puppeteer/browsers install chrome-headless-shell@137.0.7151.55 --path ~/.cache/isard-chrome
export CHROME_PATH=…   # the path the command printed, in the shell's profile
```

Then `bun run test:visual basic` draws one example: see [Visual tests](./visual-tests).

## Everything the checks run

```sh
bun run check                      # build, lint, typecheck, test, test:qgis, test:python, docs:check, docs:site
bun run check --visual             # and the visual tests
```

`bun run check` ends with a table of what passed. Before a pull request, it is what the checks will say.
