# Build

| Script | Command | What it does |
| --- | --- | --- |
| `build.ts` | `bun run build` (`build:bench` with the benchmark; `PROFILE=1` keeps the engines' names) | the WebAssembly modules (Cargo, wasm-bindgen, wasm-opt), then the package, the demo, the viewer and the examples bundled, the map description's schema, the sizes checked |
| `api/` | `bun run api` (`wasm-facade generate`; first thing `bun run build` does) | isard's plugins of wasm-facade (crates.io and npm, its version in `package.json`; `wasm-facade.toml` at the root; the package brings its extractor): its patterns (feature layers, settings) and targets, in whole files not in git (the TypeScript facade, the React components and `<isard-map>`'s attributes in `packages/typescript/src/generated/`, Python's `_map_api.py`, then the Python reference), written from the Rust declarations; `api.json`, the API wasm-facade extracts, in git; `api/schema.ts` (by the build and `docs.ts`): the map description's JSON Schema, from the `MapDescription` type written from its keys declared in Rust |
| `modules.ts` | read by the others | the WebAssembly modules, one row each: crate, who loads it, when, size (`bindings/README.md`, "Adding a module") |
| `quick.ts` | used by the others | the mark a quick build leaves (`bun run dev`): the size check, the release, the docs' site and the measures refuse it until a whole `bun run build` |
| `size.ts` | at the end of the build; `bun scripts/build/size.ts` again | the package's gzipped sizes against their budgets: over one, the build fails. Raising a budget is deliberate: see its header |
| `unused-modules.ts` | at the end of the build; `bun scripts/build/unused-modules.ts` again | `import { GeoMap }` alone bundled: an embedded wasm module in it that a map does not call fails the build |
| `sbom.ts` | `bun scripts/build/sbom.ts [out.cdx.json]` | the release's bill of materials (CycloneDX), also made by the checks |
| `qgis.ts` | `bun run qgis:package` | the QGIS plugin's archive, the viewer's build inside |
| `macos-app.ts` | `bun run app:macos` (`--host-only`: this Mac's architecture alone; `--upload`: attached to its version's GitHub release) | the native app (`apps/native`) as `target/dist/isard.app`, universal (`lipo`), its plist and icon, signed ad hoc, and `target/dist/isard-<version>.dmg`; macOS only, not notarized yet (#540) |
| `ios-app.ts` | `bun run native:ios` (`--device=NAME`: that simulator; `--no-launch`: installed only) | the native app (`apps/native`) on iOS, on Metal: built for the simulator, `target/dist/ios/isard.app` with its plist, signed ad hoc, installed on the booted simulator and launched, its output in the terminal; macOS with Xcode, not on a phone yet (#540) |
| `shipped-crates.ts` | used by `sbom.ts` | the crates a module or the command line is compiled from, with their licences |

Reading the output: the build prints `── <module>: <what it is>` before each module's Cargo output, then the sizes'
table: per budget its raw and gzipped size, the budget and how much of it is used (`OVER BUDGET` fails the build), the
package's modules folder by folder below. `app:macos` prints `── <step>` before each step (Cargo's and hdiutil's output
under it), then the app and the dmg made, their sizes, the binary's architectures and how to open them.
