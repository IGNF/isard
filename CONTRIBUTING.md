# Contributing

Thank you for helping. Isard is a map engine in two halves, a Rust core compiled to WebAssembly and a TypeScript SDK:
the [Architecture](https://ideal-adventure-zqn6y6p.pages.github.io/architecture) page shows how they work together,
the [develop guide](https://ideal-adventure-zqn6y6p.pages.github.io/guide/develop) the layout, the commands and the
release. New to the repository: [Joining isard](https://ideal-adventure-zqn6y6p.pages.github.io/contribute/)
goes from the setup to a first pull request, editors and visual tests included.

## Before you start

- Open an issue first for a change of behaviour or of the API, so that it can be discussed before the code.
- Requirements: Rust (the version of `rust-toolchain.toml`), `wasm-bindgen-cli` at the version of `Cargo.lock`, Bun.
  Then `bun install`, `bun run build` and, once per clone, `bun run setup:git`: it lets git merge `CHANGELOG.md` by
  its entries (`scripts/release/changelog-merge.ts`), so that branches merged one after the other no longer conflict on
  `[Unreleased]`. With a code assistant, also `bun run setup:agents` (see `AGENTS.md`).

## Where new code goes

The repository is cut by layer into crates (the domain and the graphic engine, pure; the systems, the only code that
knows the GPU and the browser; what builds on them) and by trade into folders, the same English names in every layer:
geodesy, services, data, networks, relief, weather, lidar,
city, cartography, imagery, defense, analysis. New code goes to its trade's folder (`packages/typescript/src/<trade>/`,
its tests in `packages/typescript/test/<trade>/`, the Rust layers' `crates/domain/layers/src/<module>/`); the base (`map/`, `layers/`, `ui/`,
`util/`…) takes only what every trade uses. A trade imports another only as `scripts/lint/trades.json` declares, without
cycles: a new dependency is added there and said in the pull request. `bun run lint` checks it (`scripts/lint/trades.ts`),
as it checks that the pure crates depend on no GPU and no browser (`scripts/lint/dependency-rule.ts`). The Rust crates
are in `crates/`, by level (domain, technique, systems), and their entry points in `bindings/` and `apps/`
([crates/README.md](crates/README.md)). Why each rule, and the
table of the trades: [Trades, and where their code lives](https://ideal-adventure-zqn6y6p.pages.github.io/contribute/domain).

## A change

1. A branch from `main`, then a pull request to `main`: `main` only takes commits whose checks pass.
2. Run what the checks run, from the root:

   ```sh
   bun run check                       # build, lint, typecheck, test, test:tools, test:qgis, test:python, docs:check, docs:site, then a table
   bun run check --visual              # and the examples in a headless browser, against recorded data
   bun run perf                        # frames, long tasks and heap of the heavy examples while dragged
   bun run perf:main                   # the same on main and on the branch, alternated: a before/after table
   ```

   `bun run perf` is not a test (its numbers depend on the machine and the network): run it before and after a change
   of the drawing or of the workers (`--headed` to draw in a window, example names to pick them, `--report` with a
   `map.report()` recorded during the drag). `bun run perf:main` does the before and after at once, main built
   apart, on a quiet machine (it refuses while a build, another measure or a game runs), and says
   whether a path is slower beyond the noise. `bun run perf:crates` compares the crates' benchmarks with main's; the
   Performance workflow runs it on each pull request that touches the Rust, and writes the table in its summary.

   The build fails when a WebAssembly module, the package's modules or a worker grows over its size budget
   (`scripts/build/size.ts`): raise it deliberately, with a line saying why.
3. Code: English, the conventions of the code around (`biome.json` for TypeScript, `rustfmt.toml` and the workspace
   lints for Rust: every public item documented, every `unsafe` justified). A Rust module's unit tests are inline at the
   end of its file, in `#[cfg(test)] mod tests { use super::*; … }` (`bun run lint` fails on a `tests.rs` under `src/`,
   `bun scripts/lint/inline-tests.ts` moves it back), a crate's integration tests in its `tests/`; the TypeScript ones in
   the package's `test/` (`packages/typescript/test/<trade>/`; the scripts' and the Python widget's beside them, in
   `scripts/` and `packages/python/js/`), the Python ones in `packages/python/tests/`. A new feature comes with its
   tests, its docs page and, when it shows on a map, an example: in its four versions (TypeScript, React, Python, web
   component), which the visual tests compare but for React's, only compiled (see Develop and release).
4. Commit messages say what changed, as a sentence; describe the change in `CHANGELOG.md` under `[Unreleased]`.

## Before merging into `main`

Green checks are not enough: each pull request is reviewed against these points before it is merged, and what falls
short is fixed in the pull request, not left for later.

- **Performance.** Speed and lightness are what isard is for. A change of the drawing, the workers or the data path
  is measured before and after (`bun run perf:main`: frame times, main thread a frame, long tasks, heap; a profile when a
  number moves) and does not make them worse without a reason written in the pull request. Sizes stay within their
  budgets, raised only on purpose: a cost in bytes may be accepted deliberately, a cost in time may not.
- **No technical debt.** No workaround, `TODO`, dead code, temporary file or test page left behind; no shortcut taken
  that the next change will have to undo. What the change found broken or awkward nearby is fixed or written down in
  an issue.
- **Readable.** A developer new to the code understands it: names that say what things are, functions of one purpose,
  the comments the code around has (why, not what), no clever trick where a plain loop reads better.
- **Clean and in the repository's conventions.** It reads like the code around it: same idioms, same structure, same
  style of comments and docs (`biome.json`, `rustfmt.toml`, the workspace lints, the code's own habits).
- **No duplication.** It reuses what exists (shaders, helpers, the geometry and style paths) rather than copying it;
  code repeated in the change is shared.
- **It fits.** It belongs where it is and agrees with the design around it (the architecture page): no second way of
  doing what the code already does, the public API consistent with the rest.

## Releases

Raising the version (`packages/typescript/package.json`, `[workspace.package]` of `Cargo.toml`, a `CHANGELOG.md` section)
and merging it to `main` is the release: the checks then publish the package on npm, with provenance, and tag it.
