# Tests beyond the unit tests

| Script | Command | What it does |
| --- | --- | --- |
| `visual.ts`, `visual/` | `bun run test:visual [names] [--update] [--record] [--shard=i/n] [--jobs=N]` | the visual tests on Playwright Test (`playwright.config.ts` at the root): each example drawn in headless Chrome from recorded fixtures, compared with its baseline |
| `port.ts` | `bun run port <examples> [--browser=firefox]` | each example drawn through WebGPU, a screenshot of each (`port-*.png` at the root) and its page's errors |
| `maplibre.ts` | `bun run compare:maplibre [names] [--out=dir]` | the visual cases' basemap views drawn by MapLibre GL JS from the same recorded tiles, style and camera: the reference for the labels (`<name>-maplibre.png` and the symbols MapLibre shows) |
| `services-fixture.ts` | `bun scripts/test/services-fixture.ts` | records the services' contract (`tests/fixtures/services.json`): the Géoplateforme's and an OGC API's real answers to the requests listed there, read by the TypeScript and the Rust tests |
| `military-symbols-fixture.ts` | `bun scripts/test/military-symbols-fixture.ts` | the military symbols' contract (`tests/fixtures/military-symbols.json` and `.png`): what milsymbol draws for 487 symbol codes, its SVG rasterized by the tests' Chrome |
| `regrid-fixture.ts` | `bun scripts/test/regrid-fixture.ts <a checkout of 71f4b84e, built>` | the characterization of the vector tiles of another grid (`tests/fixtures/regrid.json`): the source tiles the former TypeScript code asked for and the Mercator tiles it made of them, for Lambert-93, a polar grid, WorldCRS84Quad and `AdV_25832`; read by `crates/domain/layers/tests/regrid.rs` |
| `cog-fixture.py` | `uv run scripts/test/cog-fixture.py` | the GeoTIFF of two bands of floats (`tests/fixtures/cog/two-floats.tif`), written by GDAL with the floating point predictor; read by the Rust tests |
| `archives-fixture.ts` | `bun scripts/test/archives-fixture.ts` | the tile archives' contract (`tests/fixtures/{pmtiles,sqlite,mbtiles}.json`, archives in `tests/fixtures/archives/`): PMTiles read by Protomaps' reader, SQLite databases and MBTiles files written and read by SQLite; read by the TypeScript and the Rust tests |
| `tactical-fixture.ts`, `coordinate-grids-fixture.ts`, `imagery-fixture.ts`, `ifc-fixture.ts` | `bun scripts/test/<name> <a checkout of main before the port>` (each header names the commit) | what the TypeScript code gave before its port to Rust, where no reference outside isard exists: tactical graphics, coordinate grids, KLV and panoramas, IFC models |
| `tile-matrix-sets-reference.py` | its header (uv: morecantile, OWSLib) | where the tile matrix sets' documents place their matrices, taken by `tile-matrix-sets-fixture.ts` |
| `mgrs-fixture.ts`, `wkt-fixture.ts`, `proj4-fixture.ts`, `time-fixture.ts`, `mvt-fixture.ts`, `maplibre-style-fixture.ts`, `glyphs-fixture.ts`, `gltf-fixture.ts`, `ktx2-fixture.ts`, `sog-fixture.ts`, `nitf-fixture.py`, `tile-matrix-sets-fixture.ts` | `bun scripts/test/<name>` (each header says what it needs) | the other contracts of `tests/fixtures/`, each header naming the reference its values come from; `mvt-fingerprint.ts` is what the MVT one compares |
| `visual-cog-data.py`, `visual-tiles3d-data.py` | their headers | the data the visual tests' local examples read |
| `public-surface.ts` | its header | the package's public names, compared by `public-surface.test.ts` |
| `vector-pick-fixture.ts` | `bun run test:pick` (after `bun run build`; `--write` records it again) | the vector tiles' picking contract (`tests/fixtures/vector-pick.json`): the feature `pickFeature` gives at fixed points of the `vector` and `vector-3d` examples; checks by default; run by `bun run check --visual` and the CI's first visual runner |
| `check.ts` | `bun run check [steps] [--visual]` | the CI's checks in their order, each run whatever the last gave (the fuzz targets, cargo-deny and the bill of materials are the CI's alone) |
| `geopackage-elevations-fixture.py` | its header | GeoPackages of elevations written and read back by GDAL, for the tests of isard's reader |
| `fixture-corrections.ts`, `proj.ts`, `installed-version.ts`, `maplibre-views.ts` | used by the recorders and `maplibre.ts` | the corrected values of recorded fixtures, the release of PROJ and of an npm package for their provenance, the views compared with MapLibre |
| `engine-exports.test.ts` | `bun test scripts/test` | the engine's exports against the list `tests/fixtures/engine-exports.txt` |

Reading the output:

- `test:visual`: Playwright's line per case (✓ or ✘), then a summary: the failures and why, the folder of their
  pictures (`tests/visual/out/`), the `--update` command, the warnings that do not fail, and the HTML report to open
  (`bunx playwright show-report tests/visual/report`). See [docs/contribute/visual-tests.md](../../docs/contribute/visual-tests.md).
- `port`: a line per example (its screenshot, its errors), then a summary. Not a test: the pictures are to be looked at.
- `check`: each step's own output under `── <step>`, then a line per step (`✓`, `✗`, `–` left out) and the commands
  to run the failed ones again.
