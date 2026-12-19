# Tests beyond the unit tests

| Script | Command | What it does |
| --- | --- | --- |
| `visual.ts`, `visual/` | `bun run test:visual [names] [--update] [--record] [--shard=i/n] [--jobs=N]` | the visual tests on Playwright Test (`playwright.config.ts` at the root): each example drawn in headless Chrome from recorded fixtures, compared with its baseline |
| `port.ts` | `bun run port <examples> [--browser=firefox]` | each example drawn through WebGPU, a screenshot of each (`port-*.png` at the root) and its page's errors |
| `maplibre.ts` | `bun run compare:maplibre [names] [--out=dir]` | the visual cases' basemap views drawn by MapLibre GL JS from the same recorded tiles, style and camera: the reference for the labels (`<name>-maplibre.png` and the symbols MapLibre shows) |
| `services-fixture.ts` | `bun scripts/test/services-fixture.ts` | records the services' contract (`tests/fixtures/services.json`): the Géoplateforme's and an OGC API's real answers to the requests listed there, read by the TypeScript and the Rust tests |
| `military-symbols-fixture.ts` | `bun scripts/test/military-symbols-fixture.ts` | the military symbols' contract (`tests/fixtures/military-symbols.json` and `.png`): what milsymbol draws for 487 symbol codes, its SVG rasterized by the tests' Chrome |
| `regrid-fixture.ts` | `bun scripts/test/regrid-fixture.ts <a checkout of 71f4b84e, built>` | the characterization of the vector tiles of another grid (`tests/fixtures/regrid.json`): the source tiles the former TypeScript code asked for and the Mercator tiles it made of them, for Lambert-93, a polar grid, WorldCRS84Quad and `AdV_25832`; read by `crates/domain/layers/tests/regrid.rs` |
| `archives-fixture.ts` | `bun scripts/test/archives-fixture.ts` | the tile archives' contract (`tests/fixtures/{pmtiles,sqlite,mbtiles}.json`, archives in `tests/fixtures/archives/`): PMTiles read by Protomaps' reader, SQLite databases and MBTiles files written and read by SQLite; read by the TypeScript and the Rust tests |
| `vector-pick-fixture.ts` | `bun run test:pick` (after `bun run build`; `--write` records it again) | the vector tiles' picking contract (`tests/fixtures/vector-pick.json`): the feature `pickFeature` gives at fixed points of the `vector` and `vector-3d` examples; checks by default; run by `bun run check --visual` and the CI's first visual runner |
| `check.ts` | `bun run check [steps] [--visual]` | the CI's checks in their order, each run whatever the last gave |

Reading the output:

- `test:visual`: Playwright's line per case (✓ or ✘), then a summary: the failures and why, the folder of their
  pictures (`tests/visual/out/`), the `--update` command, the warnings that do not fail, and the HTML report to open
  (`bunx playwright show-report tests/visual/report`). See [docs/contribute/visual-tests.md](../../docs/contribute/visual-tests.md).
- `port`: a line per example (its screenshot, its errors), then a summary. Not a test: it exits 0, the pictures are to be looked at.
- `check`: each step's own output under `── <step>`, then a line per step (`✓`, `✗`, `–` left out) and the commands
  to run the failed ones again.
