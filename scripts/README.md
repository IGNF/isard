# Scripts

The repository's tools, run by Bun (`bun run <name>`, listed in the root `package.json`), grouped by what they are
for. Each folder's README says what its scripts do, how to run them and how to read what they print; each script's
header says the same in more detail.

| Folder | For | Run by |
| --- | --- | --- |
| [build/](./build/README.md) | the WebAssembly modules, the package, the examples; the size budgets; the bill of materials; the QGIS plugin; the native app as a Mac app and dmg | `bun run build`, `qgis:package`, `app:macos` |
| [test/](./test/README.md) | the visual tests, the examples drawn through WebGPU, the contract fixtures' makers, every check of the CI at once | `bun run test:visual`, `port`, `check` |
| [lint/](./lint/README.md) | the repository's rules: trades, pure crates, crate layout, inline unit tests, the docs' crate paths | `bun run lint` |
| [perf/](./perf/README.md) | frames, profiles, a branch against main, the benchmark, a phone's memory, a thematic map kept steady | `bun run perf`, `perf:main`, `perf:crates`, `profile`, `bench`, `feature-colors` |
| [docs/](./docs/README.md) | what the documentation site is built with: live examples, sandbox, StackBlitz, schema, calls, thumbnails | `bun run docs:site`, `docs:calls`, `docs:examples`, `docs:thumbs` |
| [release/](./release/README.md) | the npm release, its preparation, the CHANGELOG's merge driver | `bun run release:dry`, `release:prepare`, `setup:git` |
| [dev/](./dev/README.md) | the local servers (demo and examples, the viewer) and the geoid grids' generator | `bun run dev`, `viewer` |
| [shared/](./shared/README.md) | what the scripts share: arguments, local server, Chrome, numbers | imported |

The scripts' own tests (`*.test.ts`) sit beside them and run with `bun test scripts` (part of `bun run test`);
`tsconfig.json` type-checks every folder (`bun run typecheck`).
