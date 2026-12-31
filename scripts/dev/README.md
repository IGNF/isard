# Development

| Script | Command | What it does |
| --- | --- | --- |
| `dev.ts` | `bun run dev` (`--bench` with the benchmark) | a quick build (`build.ts --quick`: the modules whose code changed, without wasm-opt), the demo and the examples served by `serve.ts`, then built again at each change; the page is reloaded by hand |
| `serve.ts` | `bun scripts/dev/serve.ts` (after a build) | the demo on http://127.0.0.1:5180, the examples on `/examples/`, the benchmark on `/bench/` |
| `viewer.ts` | `bun run viewer [files...] [--port 5190] [--open]` | the local viewer on http://127.0.0.1:5190, the files given added as layers, its bridge for other tools |
| `agents-links.ts` | `bun run setup:agents` (once per clone) | the code assistants' own folders linked to `.agents/skills` and `.agents/agents`, a folder there before moved aside |
| `geoid.ts` | `bun scripts/dev/geoid.ts` (PROJ's `cct` needed) | the geoid grids of `crates/domain/geodesy` made again from PROJ's data |
| `ifc-products.ts` | `bun scripts/dev/ifc-products.ts <web-ifc package folder>` | the IFC classes' names and attributes (`crates/domain/layers/data/ifc/products.txt`) made again for another web-ifc |
| `military-symbols.ts` | `bun scripts/dev/military-symbols.ts` | the military symbols' tables of `crates/domain/layers` (`data/defense/symbols.bin`, and the list of their codes for the fixture's script) made again from the milsymbol the SDK depends on, then checked on 8000 codes at random |
| `military-glyphs.py` | `uv run --with fonttools --with certifi --with uharfbuzz scripts/dev/military-glyphs.py` | the outlines of the letters the military symbols write (`data/defense/glyphs.bin`), from Arimo at a fixed commit, downloaded and checked |
| `draco-tileset.ts` | `bun scripts/dev/draco-tileset.ts <folder>` | the `tiles3d-draco` example's tiles: a piece of the Lille photomesh, its geometry compressed with Draco, for isard-data |

Reading the output: the servers print their address and the requests they refuse; `viewer` prints the viewer's
messages as JSON lines; `geoid` prints each grid made and its error against the full grid; `draco-tileset` the tiles written and their size.
