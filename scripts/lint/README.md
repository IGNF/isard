# Lint: the repository's rules

Run together by `bun run lint` (after biome, before Cargo's fmt and clippy); each can run alone.

| Script | Command | The rule |
| --- | --- | --- |
| `trades.ts`, `trades.json` | `bun scripts/lint/trades.ts` (`--write`: the docs' table made again) | the code cut into trades; a trade imports another only as `trades.json` declares, without cycles, in TypeScript, between the crates and between the modules of `crates/domain/layers/src/` (there, the imports left to break are in `cyclesLeft`) |
| `map-surface.ts` | `bun scripts/lint/map-surface.ts` | `map.ts` a thin shell (D2): a public method of `GeoMap` outside its written list fails; declared methods go to `generated/map.ts` |
| `bare-fetch.ts` | `bun scripts/lint/bare-fetch.ts` | the SDK's requests go through `util/fetch.ts`, which applies `setAllowedOrigins` and `setRequestHeaders`; a `fetch` called directly elsewhere fails |
| `generated-folder.ts` | `bun scripts/lint/generated-folder.ts` | every generated file of the package is in `packages/typescript/src/generated/`, told by its generator's header, and no file written by hand is |
| `dependency-rule.ts` | `bun scripts/lint/dependency-rule.ts` | the pure crates depend on no GPU and no browser |
| `crate-borders.ts` | `bun scripts/lint/crate-borders.ts` | the layers never import the services nor the widgets, the graphic engine's modules import in one direction, the pure crates name no file nor network (`std::fs`, `std::net`, `ureq`) |
| `crate-layout.ts` | `bun scripts/lint/crate-layout.ts` | each crate in Cargo's layout (`src/`, `tests/`, `benches/`, `data/`) |
| `inline-tests.ts` | `bun scripts/lint/inline-tests.ts --check` (without `--check`: moves them back) | Rust unit tests inline at the end of their module |
| `doc-paths.ts` | `bun scripts/lint/doc-paths.ts` | every path the docs cite from the root (`crates/…`, `packages/…`, `scripts/…`…) exists, or from a README's own folder; none is under `.claude/`, local to a machine |
| `wasm-modules.ts` | `bun scripts/lint/wasm-modules.ts` (`--write`: the URLs and the docs' table made again) | each crate of `bindings/` has its row in `scripts/build/modules.ts`, from which the files' URLs in `engine-loader.ts` and the modules' table of `docs/architecture.md` are written; the engine's size in the README within 10 % of its row's |
| `widgets.ts` | `bun scripts/lint/widgets.ts` | the widgets (`packages/ui`) import isard's public API, React and each other only |

Reading the output: a rule that holds prints one line saying what it checked (`map-surface.ts` prints nothing); one that does not lists each offence
(the file, what is wrong, what the rule asks) and exits 1. Why each rule: [docs/contribute/domain.md](../../docs/contribute/domain.md).
