# Trades, and where their code lives

isard is meant to be kept up for ten years or more, by many people of many trades: a geodesy team, someone who knows a
data format, a cartographer, someone who knows rendering. Each of them should find their trade in one place, under the
same name everywhere, and change it without knowing the rest. This page states the rules the repository is organized
by, with why each one is there and what keeps it true; then the table of the trades; then, subject by subject, the
files that compute, draw and expose each. The [architecture](../architecture) says how the parts talk.

These rules describe the code as it is: the former base in `legacy/crates/` and the TypeScript package. The code is
moving to a target architecture, whose crates and rules are in [the target architecture](./target) (rule 8 below
says how the two sides meet).

## The rules

### 1. Performance above everything

Nothing gets slower: no data path, frame or load, measured against `main` before a change merges (`bun run perf:main`, the
first frame, `bun run profile` when a number moves; [Performance](../guide/performance)). A cost in bytes can be
accepted on purpose, written down where the budget is raised (`scripts/build/size.ts`, its history line); a cost in time
cannot. A change that cannot keep its numbers is reported with them, not merged.

**Why.** Speed and lightness are what isard is for: a map that stutters while dragged is a map nobody uses, whatever
else it does. Bytes are paid once, at the load, and can be traded against a feature knowingly; time is paid on every
frame by every user, and small losses accumulate unseen until a release is slow and no single change is to blame.
Every other rule below is followed only in a form that costs no time: one implementation of the projections, say,
was adopted because the batched calls were measured no slower ([The projections, once](#the-projections-once)).

**What keeps it true.** The review measures every change of the drawing, the workers or the data path
([Before merging](https://github.com/IGNF/isard/blob/main/CONTRIBUTING.md#before-merging-into-main)); the build fails
when a WebAssembly module, the package's modules or a worker grows past its budget.

### 2. The crates follow the layers

Rust's crates are cut by layer, not by trade: **`isard-geodesy`**, **`isard-map`** (`crates/domain/map`: the camera, the
map's time, the order of its layers) and **`isard-layers`** (`crates/domain/layers`: the data the map displays, their
state and what they prepare each frame), pure (no GPU, no browser, no I/O: their draws are lists, their GPU memory
handles); **`isard-graphic-engine`** and **`isard-data`** (`crates/technique/`), which draw and hold features without
knowing the trades; **`isard-engine`**, the engine both renderers drive, without a GPU but with its host (a
browser's or the application's: the clock, the tasks, the network, the images), filled step by step
([#538](https://github.com/IGNF/isard/issues/538)); **the renderers**, the only crates that know the GPU, `isard-wgpu` (`legacy/crates/renderers/wgpu`)
and the backends of `isard-rhi` (`crates/systems/rhi`), on which the graphic engine's renderer draws the same lists and
WGSL on Metal, never depending on wgpu ([#529](https://github.com/IGNF/isard/issues/529)); the next backends
(Linux, Windows) join them there; **`isard-tools`** (`apps/tools`), the command line `isard`: an application like `isard-native`, the one that reads and writes files. A trade
gets a crate of its own only when it is **loaded separately**, for performance (its WebAssembly module fetched only by
the maps that use it; today a crate of `bindings/` over `isard-layers`, not a crate of the trade), or **owned separately** and kept pure and self-contained
(`geodesy`). Otherwise it is a folder of its layer's crate: there are no small crates such as an `isard-networks`.

The layers and `isard-engine` are apart because they differ by what they may touch: a layer is
pure (no I/O either: its state and draws given what arrived, tested in milliseconds), the engine is the map that
makes things arrive, its host behind ports a browser or a native app implements. `scripts/lint/dependency-rule.ts`
holds them to it (`PURE`, `GPU_FREE`). The pictures both renderers draw of the same scenes are the
native application's tests (`apps/native/tests/`).

An **application** (`apps/<name>`, `isard-native`) is a host, not a layer: it may depend on the layers, nothing
depends on it, and it holds no computation a layer could test. What it would compute (a tile's polygons cut, a
label's text shaped, the tiles in view) goes to the crates of `crates/`, and the application keeps
its window, its requests and its choices (the sources, a style written by hand).

**Why.** Cargo enforces dependencies between crates only, so the boundaries that must hold for years are crate
boundaries, and the one that matters most is between the computations and the GPU. Kept so, replacing WebGPU in ten
years by something else means rewriting one crate, the renderer, against the same computations and their tests;
were the GPU's types spread through the crates, a renderer change would touch them all. A crate per trade would cost
build time, versions and boilerplate for no boundary that needs a compiler; a crate where loading differs means a map
without point clouds or weather never downloads their code, and a crate owned by a geodesy team can be changed,
tested against PROJ and released by them without knowing the engine ([Changing the geodesy](./geodesy)).

A crate renamed for its trade keeps its WebAssembly modules' names: `isard_points_bg.wasm` and `isard_potree_bg.wasm`, once
built by `isard-layers` (`lidar`), are built by `bindings/points` and `bindings/potree`, `isard-weather`'s `isard_grid_bg.wasm` by `bindings/fields`. A module's
name is its URL: an application serves the files, points the map at them (`assetsUrl`, `gridWasmUrl`…) and caches
them, and a renamed module would break those deployments for nothing the reader of the code gains.

**What keeps it true.** `scripts/lint/dependency-rule.ts`, in `bun run lint` (rule 7), which also forbids the pure crates
the applications; the size budgets, which fail the build when a module loaded on demand grows into the engine's.

### 3. The folders follow the trades, with the same names everywhere

Inside each layer, the code is cut by trade, in a folder named after it, the same English name in every layer: the
layers' `crates/domain/layers/src/<trade>/` (without a GPU), the engine's `render/<trade>/` (once the draw list of
[#501](https://github.com/IGNF/isard/issues/501) is in), the SDK's `packages/typescript/src/<trade>/` and its tests'
`packages/typescript/test/<trade>/`. The trades are geodesy, data, networks, relief, weather, lidar, city,
cartography, imagery, defense and analysis ([the table](#the-trades)).

**Why.** Cut by technical role (`basemap/`, `data/`, `layers/`, `map/`…), one trade was spread over five folders: the
vector tiles sat in `basemap/vectortiles*`, `basemap/mvt.ts`, `basemap/vectorstyle.ts`, `layers/vectors.ts`,
`layers/symbols.ts` and `map/symbol-atlases.ts`, and a newcomer had to know the engine's structure to find them. Cut
by trade, a cartographer opens `cartography/`, in the SDK as in Rust, and finds its sources, decoders, layers and
the parts of the map that serve it, with its tests in the folder of the same name; a trade is owned through one path,
which a code owners' file, a review or a workshop can name. The tests in the same folders as the code do not drift
into a tree of their own, as a mirror of an older layout would.

**What keeps it true.** `scripts/lint/trades.ts`, in `bun run lint`: every folder of `src/` and `test/`, and every module of
`crates/domain/layers/src/`, is a trade of `scripts/lint/trades.json` or of the base, and every trade's folder exists.

### 4. The base holds only what every trade uses

Besides the trades, the SDK has a base: the map's shell (`map.ts`, `map/`: the frame loop, the events, the engines, the
canvas, the layer stack, the workers' pool), the layers' base (`layers/`), the overlays and controls (`ui/`), the
bindings (`react/`, `bind/`, `element.ts`), the workers' entry points (`workers/`: each job of the workers
lives in its trade's `worker/` folder, `cartography/worker/`, `city/worker/`, as does each task of the task workers,
`lidar/worker/` and `weather/worker/` included), the decoding
plumbing (`decoding/`: the tasks' protocol, the page's pool, the worker's runner), the style expressions every layer evaluates
(`style/`), the helpers (`util/`), the entry points at the root of `src/`. One more folder is the base because it
belongs to no trade:
`wasm/`, the bindings the build generates for every module. A file used by several trades goes to the base, or to
`data/` when it is a format. In Rust, what every trade uses is mostly in crates of its own: the camera and the tiles in
view (`crates/domain/map/src/camera/`), and in `crates/technique/graphic-engine/src/` the tiles' loading (`streaming`),
the raster tiles' pool and its page tables (`renderer/pages`: the ground's imagery, the relief and the draped layers
share it), the draw list (`renderer/frame`) and picking (`renderer/picking`). In `isard-layers`, the base is
`backdrop` (the sky and the body), `custom` (an application's own layer) and `maplibre_style` (the style expressions).

**Why.** A base that takes what does not fit elsewhere becomes the catch-all that `isard-core` had become ("camera and
its views, tile selection, labels and geometry"), where every trade depends on everything and no one owns anything.
Holding only what every trade uses, it stays small and stable, and the code of a trade stays in the trade.

**What keeps it true.** The list of the base's folders is in `scripts/lint/trades.json`, so a new folder is a reviewed
decision; the review asks of a file put there which trades use it.

### 5. The dependencies between trades are declared, without cycles

A trade may import another only as `scripts/lint/trades.json` declares (`uses`): cartography uses city for its extruded
buildings and its trees, city uses data for its features, every trade may use geodesy and the base. The declared
graph has no cycle.

**Why.** Undeclared, the imports between trades grow both ways until no trade can be understood, tested or replaced
without the others: the same tangle as one folder, spread over eleven. Declared, the graph says which trades a change
can reach, which a newcomer can ignore, and what a trade needs to be loaded or moved on its own; without cycles,
the trades can be read, built and tested from the bottom up.

**What keeps it true.** `scripts/lint/trades.ts` reads every import between the trades' folders of `src/` and fails on an
undeclared one or a cycle, naming the file; between the trades' crates, the same of their `Cargo.toml` dependencies (a
crate is a trade's when it is among the trade's Rust places). In `crates/domain/layers/src/`, it reads the
`crate::<module>` paths (the tests' left out) and fails on a cycle between modules; the four imports that close one
today are listed in `trades.json` (`cyclesLeft`), and one no longer needed fails too, so that the list only shrinks. A helper or fixture of the tests' `shared/` used by one folder only fails too: its place is there.

### 6. Each crate in Cargo's layout, the tests beside their trade

A crate holds `src/`, its unit tests inline at the end of the module they test (`#[cfg(test)] mod tests { … }`),
`tests/` for the integration and acceptance tests through its public API (those that read the repository's shared
fixtures, `tests/fixtures/crs.json` and `geoid.json`, or an example's data: the geodesy's against
PROJ), `benches/`, and `data/` for the crate's own data and fixtures (the geoid's grids, the tiles and point cloud
chunks its tests decode, the native frames' pictures). A characterization fixture recorded for a legacy-to-target
port stays in `tests/fixtures/` until its test leaves legacy, then moves with it into the target crate's `data/` (as
`vector-draws.json`, `mesh-uploads.json`). The fixtures shared by the Rust and the TypeScript stay at
the repository's root. The SDK's tests are in `packages/typescript/test/<trade>/`, the base's in the folder of the
same name, the helpers and fixtures they share in `test/shared/`.

**Why.** One layout everywhere means a reader knows where a crate's tests, benchmarks and data are before opening it,
and a tool (the checks, an editor, `cargo`) finds them without being told. Unit tests at the end of their module, as
Rust has them, are read and changed with the code they test; integration tests through the public API catch what a
change of the internals breaks for the callers.

**What keeps it true.** `bun run lint` fails, for the crates of `crates/`, `legacy/crates/` and `bindings/` and the Rust applications of `apps/`, on a
data file in a crate's `src/`, a crate folder other than `src/`,
`tests/`, `benches/` and `data/`, and code of `src/` that reads a file outside its crate's `src/` and `data/`
(`include_str!`, `include_bytes!`, a path joined to `CARGO_MANIFEST_DIR`: such a test belongs in `tests/`), through
`scripts/lint/crate-layout.ts`; on a test file under `src/` (`scripts/lint/inline-tests.ts`); and, through
`scripts/lint/trades.ts`, on a folder of `test/` that is no trade and no folder of the base.

### 7. The pure crates never depend on the GPU or the browser

The domain's crates and the graphic engine depend on neither wgpu, naga, web-sys, js-sys nor wasm-bindgen. Their
WebAssembly modules are crates of their own, in `bindings/`.

**Why.** What has no GPU and no browser is tested natively, in milliseconds, by `cargo test`, and runs in the command
line and in a native application as in the page; one such dependency, even indirect, would pull the GPU or the
browser into every test and every user of the crate, and the renderer would no longer be replaceable on its own.

**What keeps it true.** `scripts/lint/dependency-rule.ts`, in `bun run lint`: each pure crate's whole tree read by
`cargo tree`, every target, every feature but those of its module.

### 8. The target never depends on the former base

The Rust crates are in two places while the code moves to its target architecture (decided on 2026-11-26):
`legacy/crates/`, the former base the package and the native app still build on, frozen (fixes only), and `crates/`,
the target. Rules 1 to 7 above describe the former base and the TypeScript package as they are; the target's crates,
their modules and their rules are in [the target architecture](./target). No crate of `crates/` depends on a crate of
`legacy/`, not even for its tests; the reverse is allowed, and `apps/` and `packages/` use both.

**Why.** The target is rebuilt notion by notion from the decisions, not on the code it replaces: one dependency on
`legacy/` would carry its shape into the target and keep `legacy/` alive for good. Without any, each notion ported is
one less in `legacy/`, and the folder can be deleted once it is empty of users.

**What keeps it true.** `scripts/lint/dependency-rule.ts`, in `bun run lint`: every path dependency of a crate of
`crates/`, of any kind, read from `cargo metadata`.

## The trades

One table for every layer, made from `scripts/lint/trades.json` (`bun scripts/lint/trades.ts --write`; `bun run lint` fails when
it differs). "Uses" are the trades a trade may import; "Rust" is where its code lives, a folder of `crates/domain/layers/src` named after
the trade when it has one there.

<!-- trades: made by `bun scripts/lint/trades.ts --write` from scripts/lint/trades.json -->

| Trade | What it holds | TypeScript | Rust | Uses |
|---|---|---|---|---|
| **geodesy** | Reference systems, projections and their convergence, the geoid, MGRS | `src/geodesy/` | `crates/domain/geodesy` | — |
| **services** | Remote services, one question and one answer each: geocoding, routes and isochrones, altitudes at points, catalogs (WMTS capabilities, OGC API collections); the Géoplateforme's by default | `src/services/` | `crates/domain/services` | — |
| **data** | Features and the exchange formats: GeoJSON, GeoArrow and columns, Shapefile, KML, GPX, CSV, TopoJSON, WKB, MVT, WFS; the feature layers | `src/data/` | `crates/domain/layers/src/feature_layers` | geodesy |
| **networks** | Networks and their flows of traffic | `src/networks/` | `crates/domain/layers/src/networks` | data |
| **relief** | Elevation models, DTED, the relief composed of several sources, ground shaders | `src/relief/` | `crates/domain/layers/src/relief` | data |
| **weather** | A model's grids (GRIB2, NetCDF), the wind, the particles carried by a flow | `src/weather/` | `crates/domain/layers/src/fields` | analysis, geodesy |
| **lidar** | Point clouds (COPC, LAZ, EPT, Potree): their formats, their layer, a point picked | `src/lidar/` | `crates/domain/layers/src/lidar` | data, geodesy |
| **city** | Buildings and the 3D city: extrusions and roofs, 3D Tiles, IFC, glTF and COLLADA models, trees, volumes | `src/city/` | `crates/domain/layers/src/city` | data, geodesy, networks |
| **cartography** | Basemaps: raster sources (WMTS, TMS, COG, NITF, PMTiles, MBTiles, GeoPackage, OGC API tiles), rasters in another grid, vector tiles, labels, the Géoplateforme, the grids drawn on the map | `src/cartography/` | `crates/domain/layers/src/coordinate_grids`, `crates/domain/layers/src/labels`, `crates/domain/layers/src/vector_tiles`, `crates/domain/layers/src/xyz` | city, data, geodesy, relief, services, weather |
| **imagery** | Panoramas, photos, Panoramax, videos and their KLV, images thrown from where they were taken | `src/imagery/` | `crates/domain/layers/src/imagery` | city, geodesy |
| **defense** | Military symbols and tactical graphics (isard/military) | `src/defense/` | `crates/domain/layers/src/defense` | cartography, data |
| **analysis** | Lines of sight, viewsheds, clipping volumes, the wind through a city's streets | `src/analysis/` | `crates/domain/analysis` | geodesy |
| *base* | What every trade uses: the map's shell, the layers' base, the overlays and controls, the bindings, the workers, the style expressions, the decoding plumbing, the helpers | `src/bind/`, `src/decoding/`, `src/layers/`, `src/map/`, `src/react/`, `src/style/`, `src/ui/`, `src/util/`, `src/wasm/`, `src/workers/`, the files at the root of `src/` | `crates/domain/layers/src/backdrop.rs`, `crates/domain/layers/src/custom`, `crates/domain/layers/src/maplibre_style` | |

<!-- trades: end -->

A trade added: its entry in `scripts/lint/trades.json`, its folders, then `bun scripts/lint/trades.ts --write`. A dependency
added between two trades: its `uses`, said and reviewed in the pull request, never one that closes a cycle (what both
need goes to the lower trade, or to the base when every trade uses it).

## By subject

A question of geodesy, projections or labels usually has three answers: the computation, in a pure crate; the drawing, in
the trade's layer (`crates/domain/layers/src/<trade>/`, without a GPU) and the renderers (`legacy/crates/renderers/wgpu/src`, mostly `render/`); the API and the data, in the trade's folder of the package
(`packages/typescript/src/<trade>/`). The domain's computations also run before the map, in the command line
(`apps/tools`).

### Geodesy and the geoid

|                | Files                                                                                                                                                                                                                                                                                                                                                                                                                     |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Computation    | `crates/domain/geodesy/src/body.rs` (the bodies' ellipsoids: WGS 84, the Moon, Mars; ECEF to longitude, latitude and height, the east-north-up axes), `crates/domain/geodesy/src/geoid.rs` (the IGN's grids, mainland and overseas, `geoid::height`; the grids described in `data/geoid/grids.json`, read by `build.rs`), `crates/domain/layers/src/relief/altitudes.rs` (the relief's altitudes raised to the ellipsoid) |
| Drawing        | `crates/domain/layers/src/xyz/attempt.rs` (the relief's tiles), `crates/domain/layers/src/city/tiles3d/layer/load.rs` (a 3D Tiles tile in altitudes raised under its anchor), `render/layers/points/copc.rs`                                                                                                                                                                                                                        |
| API and data   | `map.ts` (`geoidHeight`), `city/tiles3d.api.ts` and `lidar/pointclouds.ts` (their `geoid` option), `cartography/geoplateforme.ts`; the guide: [the relief and the geoid](../guide/basemaps)                                                                                                                                                                                                                               |
| Before the map | `apps/tools/src/geojson.rs` and `warp.rs` (`isard heights`: a GeoJSON's or a GeoTIFF's heights)                                                                                                                                                                                                                                                                                                                           |

### Projections and CRSs

|                | Files                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Computation    | `crates/domain/geodesy/src/projection/conic.rs` (Lambert-93, the CC zones, the polar stereographic grids: `Conic`), `crates/domain/geodesy/src/projection/transverse.rs` (the UTM zones and the overseas grids, Krüger's series), `crates/domain/geodesy/src/projection.rs` (`Projection`: either, by EPSG code), `crates/domain/geodesy/src/crs.rs` (the CRSs by name, longitudes and latitudes and Web Mercator with them), `crates/domain/geodesy/src/file_crs.rs` (the CRS a file says it is in: its WKT, a proj4 definition, an EPSG name; a `.prj`'s CRS, `read_prj`), `crates/domain/geodesy/src/wkt.rs` (a WKT read into its tree), `crates/domain/geodesy/src/mgrs.rs` (UTM and MGRS); the flat views' planes round their center in `crates/domain/map/src/camera/conic.rs`, `transverse.rs` (its series for the GPU) and `plane.rs` (`PlaneFrame`) |
| Drawing        | `crates/technique/graphic-engine/src/shaders/shared/view.wgsl` (a point placed on the projection's plane: `project_up`, `isard_series_offset`), `crates/domain/map/src/camera/uniforms.rs`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| API and data   | `geodesy/geodesy.api.ts` (the CRSs, generated from `bindings/geodesy`: the class `Crs`, `getCrs`, `registerCrs`, `forwardMany` and `inverseMany` for arrays), `data/reproject.ts` (`reproject`), `projections.ts` (`isard/projections`), the rasters of another grid (planned by `crates/domain/layers/src/xyz/reprojection.rs`) and its vector tiles (recomposed by `crates/domain/layers/src/vector_tiles/regrid.rs`), `crsOfWkt` in `geodesy/wkt.ts`, UTM and MGRS in `geodesy/geodesy.api.ts` (generated by `bun run api` from `bindings/geodesy-texts/src/mgrs.rs`); the guides: [projections](../guide/projections), [Lambert-93](../guide/lambert93)                                                                                                                                                                                                                                           |
| Before the map | `apps/tools/src/geojson.rs` (`isard reproject` of GeoJSON), `raster.rs` and `warp.rs` (of a GeoTIFF), `proj.rs` and `geoid_check.rs` (`isard proj-check`: `tests/fixtures/crs.json` and `geoid.json` made again with PROJ); the guide: [data prepared before the map](../guide/prepare)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |

### Orientation and the meridians' convergence

|                | Files                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Computation    | `crates/domain/geodesy/src/projection.rs` (`convergence_and_scale`: the meridians' convergence and the scale factor of each projection), `crates/domain/geodesy/src/orientation.rs` (`Attitude::true_north`: a vehicle's attitude turned from a grid's north), `crates/domain/map/src/camera/plane.rs` (`PlaneFrame::axes`: the east and north on a flat view's plane, turned by the convergence), `crates/domain/map/src/camera/frames.rs` (the ECEF and east-north-up frames placed in the view) |
| Drawing        | `crates/technique/graphic-engine/src/shaders/shared/view.wgsl` (a conic plane turned by the convergence at its center), `shaders/layers/models.wgsl` (`enu_at`: a model's axes turned by it)                                                                                                                                                                                                                                                                                                       |
| API and data   | `geodesy/geodesy.api.ts` (`gridNorth`: a CRS's north as a bearing, behind `map.gridNorth`; `crates/domain/layers/src/coordinate_grids/` computes the grid, `cartography/coordinate-grids.ts` draws it), `isard-layers::imagery::read` (a vehicle's attitude in a CRS's grid turned to true north by `Attitude::true_north`), `city/ifc.ts`                                                                                                                                                         |
| Before the map | `apps/tools/src/panoramas.rs` (`isard attitudes`: a vehicle's panoramas to longitudes, latitudes and true north)                                                                                                                                                                                                                                                                                                                                                                                   |

### Camera

|              | Files                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Computation  | `crates/domain/map/src/camera.rs` and `camera/` (the globe, the plane, the first person, the interactions, `fit`, the clearance over the relief), `crates/domain/map/src/navigation.rs`, `navigation/flight.rs`, `navigation/requests.rs` and `navigation/controls.rs` (gestures, collisions, the relief followed, `easeTo` and `flyTo`, the application's camera requests read once, the keys, the wheel's easing, the inertia and the street-level flight), `crates/domain/map/src/camera/tiles.rs` (`TileMeasure`, `StreamedTiles`: the tiles in view the camera measures), `crates/domain/map/src/camera/visible.rs` (what a layer over the ground reads of the view: its squares in view, its look, the globe's horizon), `crates/technique/graphic-engine/src/renderer/overlay.rs` (positions relative to an origin, for the GPU's 32-bit floats) |
| Drawing      | `legacy/crates/renderers/wgpu/src/engine/camera.rs` (set, moved, following the relief), `render/shared/view.rs` (the frame's view, written once a frame)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| API and data | `map.api.ts` (generated from `crates/domain/map/src/navigation/api.rs`: `getCamera`, `setCamera`, `easeTo`, `flyTo`, `fitBounds`, `getBounds`, `getFirstPerson`, `setFirstPerson`), `ui/interaction.ts` (reads the mouse, touch and keyboard events and hands raw values over: the gestures are in `isard_map::navigation::controls`), `util/geo.ts` (Web Mercator on the page and in the workers)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| From the CLI | `apps/tools/src/tiles.rs` (`isard tiles`: the tiles a camera chooses, as the ground drawn alone streams them, and the globe's blend)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |

### Styles and labels

|              | Files                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Computation  | `crates/domain/layers/src/maplibre_style/` (a MapLibre style evaluated for the vector tiles' features, as MapLibre does: `tests/fixtures/maplibre-style.json`), `crates/technique/data/src/style.rs` (a vector tile feature's style per primitive), `crates/technique/graphic-engine/src/renderer.rs` (packed into texels), `crates/technique/graphic-engine/src/renderer/feature_tables.rs` (the floats per feature of the other layers, the texels each layer keeps, their tables on the GPU), `crates/technique/data/src/style/layer.rs` (a feature layer's layer-wide style, the zoom stops), `crates/domain/layers/src/labels/placement.rs` and `placement/` (`build.rs`, `on_screen.rs`: the labels laid out and placed, `tests/fixtures/label-placement.json`), `crates/technique/graphic-engine/src/renderer/collisions.rs` (the boxes on screen tested in one grid), `crates/domain/layers/src/labels/glyphs.rs` (the glyph ranges read, `tests/fixtures/glyphs.json`), `crates/technique/graphic-engine/src/scene/text.rs` (a text shaped, for a native host) |
| Drawing      | `crates/domain/layers/src/labels/layer.rs` (the labels without a GPU: their tables, quads and fades, their style), `legacy/crates/renderers/wgpu/src/render/layers/symbols.rs` (the page API, the atlases) and `crates/technique/graphic-engine/src/shaders/layers/symbols.wgsl` (glyphs from signed distance fields, icons, the fades), the shaders of each feature layer reading the style texels                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| API and data | `isard-layers::labels::api` (`addSymbols` declared, generated as `cartography/symbols.api.ts`), `cartography/symbols.ts` (its base: the labels made on the page), `cartography/glyphs.ts` (the text shaped), `cartography/icons.ts`, `style/floats.ts` (what each float of a feature layer holds), `style/values.ts` (a style's values for the features the page lists, `isard-layers::feature_layers::values`), `VectorTiles.labels` (a basemap's labels: an engine vector tile layer with labels, joined by `isard-layers::labels::layer`); the pages: [styling](../layers/styling), [labels](../layers/labels)                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |

### Rasters

|              | Files                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Computation  | `packages/typescript/src/cartography/raster.ts` (the raster layer's hand-written base: where its tiles come from: a COG, a PMTiles archive, Web Mercator tiles or the tiles of another grid, which the engine plans), `cartography/archives.ts` (a tile of a PMTiles archive, an MBTiles file or a GeoPackage's tile table, `pmtiles://`, `mbtiles://`, `gpkg://`, and a COG's grid and tiles, `cog://`, read by the archives module, `bindings/archives`: `crates/domain/layers/src/xyz/archive` and `xyz/cog.rs` over `crates/technique/graphic-engine/src/formats/tiff.rs`), `cartography/nitf.ts` (a NITF image's tiles made by the NITF module, `bindings/nitf`: `xyz/nitf.rs` over `formats/nitf.rs`), `crates/domain/layers/src/xyz/reprojection.rs` (a raster in another grid: each Web Mercator tile planned from the source's tiles, its CRS behind the `SourceCrs` port), `xyz/geoplateforme.rs` (the Géoplateforme's templates and its Lambert-93 matrix sets) |
| Drawing      | `crates/domain/layers/src/xyz/tiles.rs` (the tiles streamed by the view, on `crates/domain/map/src/ground/pyramid.rs`), `crates/domain/layers/src/xyz/layer.rs` (their requests and uploads; `xyz/source_images.rs`: the source images of another grid's tiles), `crates/technique/graphic-engine/src/renderer/pages/slots.rs` (a tile of another grid drawn into its slot from its plan, the masks), `crates/technique/graphic-engine/src/renderer/` (`Material::RasterReprojection`, the ground's pass), `legacy/crates/renderers/wgpu/src/render/layers/raster.rs` and `raster/caps.rs` (the polar caps) |
| API and data | `RasterLayer` declared in `crates/domain/layers/src/xyz/api.rs`, generated into `cartography/raster.api.ts` over its base `cartography/raster.ts`; the workers' `cog` and `nitfTile` tasks (`decoding/task-runner.ts`, typed in `decoding/tasks.ts`); the tests in `packages/typescript/test/cartography/` (`archives.test.ts`, `pmtiles.test.ts`, `mbtiles.test.ts`, their files in `fixtures/`); the page: [rasters](../layers/rasters)                                                                                                                                                                                         |

A new raster format, today: its reader in Rust, bounds-checked, in `crates/technique/graphic-engine/src/formats/`
(the bytes: as `tiff.rs`, `nitf.rs`) and its tiles in `crates/domain/layers/src/xyz/` (its grid, its URL scheme: as
`cog.rs`, `nitf.rs`, `archive/`), exported by a module of `bindings/`; in TypeScript only what loads that module and
asks a worker for a tile (`archives.ts`, skill `add-a-worker-message`). A raster on its own grid gives the engine
that grid (`raster.ts`, `engineGrid`), which plans and draws its tiles as any other grid's. Its contract test and a small
fixture in the crate's `tests/`; its section in [rasters](../layers/rasters). In the target, rasters and
terrain in tiles go to `isard-layers::xyz` (**Decided**, [the target architecture](./target)); a new
format added now follows [the transition rule](./target#the-transition-rule).

### Geometry

|              | Files                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Computation  | `crates/technique/graphic-engine/src/scene/` (`shapes`: polygons triangulated and cut along a grid; `pieces`, `polylines`: lines; `prisms`: how high a square's prisms reach over the relief; `clip`: rings and lines cut to a tile; `simplify`), `crates/domain/map/src/camera/visible.rs` (the squares in view of a layer over the ground, its look), `crates/domain/layers/src/city/extrusion.rs` (extruded, their roofs), `crates/domain/layers/src/networks/` (a network's levels of detail, its style), `crates/domain/layers/src/vector_tiles/` (a vector tile read, styled, cut and made ready for the GPU in one task, `prepare.rs`, for the workers and a native host alike)                                                                                                                                                                                                                                                      |
| Drawing      | `crates/technique/graphic-engine/src/renderer/tiles.rs` (the vector tiles' buffers made at the upload step, the draw list each frame); `crates/domain/layers/src/city/extrusion/layer.rs`, `city/volumes.rs` (the extruded blocks, the volumes); `crates/domain/layers/src/networks/layer.rs` (the network), `vector_tiles/drawn.rs` and `vector_tiles/drawn/` (the vector tiles): their state, draw lists and resources; `crates/technique/graphic-engine/src/renderer/overlay.rs` (the anchor of a layer over the ground and its page tables over the relief and a draped raster), `renderer/frame.rs` (`LayerFrame`: what a layer reads to prepare a frame); `legacy/crates/renderers/wgpu/src/render/layers/features/` (fills, lines, circles, volumes), `render/layers/extrusions.rs`, `render/layers/network.rs`, `render/layers/vectors.rs` and `vectors/` (the page API and the passes only wgpu has over the scene's layers) |
| API and data | `data/features.ts` and `data/features.api.ts` (from `isard_layers::feature_layers::api`, over `FeatureLayerBase`), `data/files.api.ts` (a file's options, a module of its own: the decoding workers read it), `city/extrusions.api.ts` and `city/volumes.api.ts` (from `isard_layers::city::{extrusion,volumes}::api`, over their bases `city/extrusions.ts`, `city/volumes.ts`), `networks/network.api.ts` (from `isard_layers::networks::api`; `networks/network.ts` projects its nodes), `cartography/vectors.ts`, `cartography/vectors.api.ts` (from `isard_layers::vector_tiles::api`), `cartography/vectortiles/styles.api.ts` (from `crates/domain/layers/data/vector-styles.json`), `cartography/worker/vectors.ts` (a vector tile prepared by the vector tiles module, copied out to the page), the formats of `data/` (`columns.ts`, `geoarrow.ts`, `shapefile.ts`, `kml.ts`, `gpx.ts`, `mvt.ts`…)                                                                                                                                                             |
| From the CLI | `apps/tools/src/draws.rs` (`isard draws`: the scene's draw lists and the frame's walk, without a GPU)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |

### 3D Tiles and point clouds

|              | Files                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Computation  | `crates/domain/layers/src/city/tiles3d/` (`tileset.rs`, `volume.rs`, `implicit.rs`: a tileset, its bounding volumes and implicit tiling read; `source.rs`: its tiles as the tree `crates/technique/graphic-engine/src/streaming.rs` traverses, measured by `crates/domain/map/src/camera/volumes.rs`; `content.rs` and `content/`: b3dm, i3dm, cmpt, pnts, the glb; `metadata.rs`: the features' properties), `crates/technique/graphic-engine/src/formats/` (the generic formats: `sog.rs`, `gltf.rs` and `gltf/` with its accessors, splats and animation, `meshopt.rs`, `draco.rs`, `ktx2.rs`, `texture.rs`: images compressed for the GPU, `bytes.rs`) and `crates/technique/graphic-engine/src/scene/rig.rs` (a model's pose); `crates/domain/layers/src/lidar/` (`copc.rs`, `ept.rs`, `potree.rs`, `potree1.rs`, `las.rs`, `laz.rs`, `points.rs`: a node's points decoded, the browser's workers' and the native engine's; `source.rs`: a cloud's cells, files, heads, pages and nodes as the tree `streaming.rs` traverses; `style.rs`: the default classes and ramp)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| Drawing      | `crates/domain/layers/src/city/models.rs` and `models/paths.rs` (a model layer's instances, their paths, those in view), `crates/domain/layers/src/city/placed.rs` and `placed/` (the trees, street lamps and furniture a vector tile's data places: `tests/fixtures/placed.json`), `crates/technique/graphic-engine/src/renderer/models.rs` (a model drawn at its instances: their buffer, its palette, its draws), `crates/domain/layers/src/city/models/layer.rs` (the two held together with the relief under the instances and the drape), `crates/technique/graphic-engine/src/renderer/meshes.rs`, `meshes/vertices.rs` and `images.rs` (a decoded mesh uploaded, a model's or a 3D tile's: its vertices as the GPU takes them, its buffers, its images), `legacy/crates/renderers/wgpu/src/render/layers/models.rs` and `models/` (their loading: natively, in the browser's workers), `crates/technique/graphic-engine/src/renderer/tiles3d.rs` (the 3D Tiles' drawing without a GPU: the tiles in order, their uniforms, their draws), `renderer/splats.rs` (the Gaussian splats without a GPU: their order, their sort and projection), `renderer/fades.rs` (the tiles' fades), `crates/technique/graphic-engine/src/renderer/compute.rs` (the kernels and their dispatches, every backend's, walked by `renderer/encode.rs`), `crates/domain/layers/src/city/tiles3d/layer.rs` and `tiles3d/` (the 3D Tiles layer without a GPU: `load.rs` its requests, `fetch.rs` the browser's, `content.rs` the decoded tiles uploaded through any backend), `legacy/crates/renderers/wgpu/src/render/layers/tiles3d.rs` and `tiles3d/` (`backend.rs`: its uploads on wgpu; `gpu.rs`: a browser's uploads into the graphic engine's meshes), `render/layers/points.rs` and `points/copc/`, `crates/technique/graphic-engine/src/shaders/layers/points/edl.wgsl`, `crates/technique/graphic-engine/src/renderer/points.rs` (a point cloud's points without a GPU: a slot of uniforms a node, the look, the palette and the ramp, their numbering in the picking pass, the level their size follows), `crates/technique/graphic-engine/src/renderer/edl.rs` (Eye-Dome Lighting, one per layer that asks for it: its targets off the frame, its uniforms, its draw), `crates/technique/graphic-engine/src/shaders/layers/points/points.wgsl` |
| API and data | `city/tiles3d.api.ts` (generated from `isard_layers::city::tiles3d::api`, `addSplats`' options from `city::splats::api`) and its hand-written base `city/tiles3d.ts`, `lidar/pointclouds.ts`, `city/models.api.ts` (generated from `isard_layers::city::models::api`) and its numbers `city/model-numbers.ts`, `decoding/tasks.ts` (the task workers' one protocol), `decoding/task-pool.ts` (the page's pool, which also runs the tasks in the page without workers), `decoding/task-runner.ts` (a task run by its name) with the task itself in `city/worker/tiles3d.ts`, `workers/decoder.worker.ts` and `workers/decoder.page.ts` (the worker's and the page's entry points) |
| From the CLI | `apps/tools/src/inspect/tiles3d.rs` and `inspect/lidar.rs` (`isard inspect`: a tile, a LAS, LAZ or COPC file as the crates read it)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |

### Analyses

|              | Files                                                                                                                                                                                                                                                                                      |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Computation  | `crates/domain/analysis/src/visibility/viewshed.rs` (the observers, their views), `crates/domain/analysis/src/visibility/sight.rs` (lines of sight: the page's objects read, the narrow view, a line's result and the relief's profile under it), `crates/domain/analysis/src/visibility/clip.rs` (the page's clipping volume read and placed, then in a view's frame, every backend's) |
| Drawing      | `crates/technique/graphic-engine/src/renderer/viewshed.rs` and `crates/technique/graphic-engine/src/shaders/analysis/viewshed/*.wgsl` (the passes the analysis declares, run on wgpu and Metal: a depth cube per observer, its faces drawn by the frame's walk, its comparison, the tint a fill of the hook `filter_color`), `crates/domain/analysis/src/visibility/viewshed/drawn.rs` (the state every backend shares); the lines of sight kept by the engine (`crates/domain/analysis/src/visibility/sight/drawn.rs`) and drawn as outlines (`crates/technique/graphic-engine/src/renderer/outlines.rs`) for wgpu and Metal alike; the clipping volume kept by the engine's map (`legacy/crates/engine/src/map.rs`) for wgpu and Metal alike |
| API and data | `crates/domain/analysis/src/visibility/api.rs` (declared, generated into `map.api.ts`), `analysis/sight.ts` (the wait for a line's measure, the lines drawn), `analysis/clip-volume.ts` (the volume's handles) |

### Panoramas

|              | Files                                                                                                                                                                                                                                                                                                                                                    |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Computation  | `crates/domain/layers/src/imagery/` (`klv`: a video's KLV metadata and its cameras; `panorama`: the cameras, their intrinsics and distortion, their matrices; `projector`: an image thrown from where it was taken), `crates/domain/map/src/camera/observer.rs` (where a projector or a viewshed looks from)                                             |
| Drawing      | `crates/technique/graphic-engine/src/renderer/projections/` (`panorama`, `projectors`, `quads`: the passes over the frame, the images copied through `isard_rhi::memory`) and `crates/technique/graphic-engine/src/shaders/media/*.wgsl`; `legacy/crates/renderers/wgpu/src/engine/imagery.rs` (the page's numbers, the projectors' depths of the scene) |
| API and data | `imagery/panoramas.ts`, `imagery/scene-images.ts` (the page's side of `addPanoramas`, `addProjectedImage` and `addVideo`, declared in `isard-layers::imagery::api`; Panoramax in `isard-layers::imagery::panoramax`, through the imagery module); the guide: [street view](../guide/streetview) |

### Weather

|              | Files                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Computation  | `crates/domain/layers/src/fields` (`grib.rs`, `netcdf.rs`, `ccsds.rs`: a model's files read into grids, `crates/technique/data/src/grids.rs`, their CF times by `isard_map::time::dates`), `crates/domain/analysis/src/street_wind.rs` (the wind round a city's buildings), `crates/domain/layers/src/fields/street_wind.rs` (its layer and its task, the square read from the vector tiles), `crates/technique/graphic-engine/src/scene/flow.rs` (the particles carried by the field) |
| Drawing      | `crates/technique/graphic-engine/src/renderer/flow.rs` (the trails, the ring written a slot at a time), `crates/domain/layers/src/fields/layer.rs` (the layer, what the camera sees), `legacy/crates/renderers/wgpu/src/render/layers/flow.rs` (the page API) and `crates/technique/graphic-engine/src/shaders/layers/flow.wgsl`                                                                                                                                                       |
| API and data | `crates/domain/layers/src/fields/api.rs` (declared there, generated: `weather/flow.api.ts` with `map.addFlow`, `map.readGrids`, `map.windFields`, `weather/street-wind.api.ts` with `map.addStreetWind`), `crates/domain/layers/src/fields/task.rs` (a file's grids read on the decoding workers, `bindings/fields`); the page: [flows](../layers/flows)                                                                                                                               |
| From the CLI | `apps/tools/src/inspect/weather.rs` (`isard inspect`: a GRIB2 or NetCDF file's grids)                                                                                                                                                                                                                                                                                                                                                                                                  |

## Choices, and why

### The projections, once

Lambert-93, the CC zones, UTM and the polar grids are written once, in Rust: `crates/domain/geodesy/src/projection`
([#499](https://github.com/IGNF/isard/issues/499)), on any ellipsoid. The engine places its flat views with it, the
command line reprojects files with it, and the SDK's built-in CRSs are a thin facade over it: `geodesy/geodesy.api.ts`, generated from `bindings/geodesy`, calls the
crate's WebAssembly module (`geodesy/module.ts`, `bindings/geodesy/src/crs.rs`), only the CRSs an application plugs (proj4)
computed elsewhere. One file of reference points made with PROJ checks them, `tests/fixtures/crs.json`
([#497](https://github.com/IGNF/isard/issues/497)): read by `cargo test` and by `bun test` (the facade, `gridNorth`),
made again by `isard proj-check`. How to change them: [changing the geodesy](./geodesy).

**Why one implementation, at the cost of a module.** Written twice, the projections drifted apart unseen (the panoramas'
convergence was 0.3 % short in the page, its metric spherical): isard is to be kept up for years by many people, a
geodesy team among them, who should find one source of truth and not need to know the page or the engine. The module
weighs 20 KB of WebAssembly gzipped (30 KB with its base64 and bindings, `isard_geodesy` in `scripts/build/size.ts`) where
the TypeScript formulas took 2.5 KB.

**How it stays synchronous and fast.**

- Its bytes are embedded in the package (`wasm/isard_geodesy_wasm.js`, made by the build) and compiled when the
  package is imported (`new WebAssembly.Module`, a fraction of a millisecond): no URL to resolve, no `await` before
  `getCrs`, `reproject` or `gridNorth`, nothing for a bundler to configure. No worker loads it: the page alone names
  CRSs, the vector tiles of another grid made by a module of their own (`bindings/regrid`).
- The bulk paths make one call for all their points, on typed arrays: `reproject` (every position of a collection
  in one array), the feature layers (a GeoJSON collection naming its CRS read as it is given, its positions made
  Mercator in one call into the arrays the engine takes, without a reprojected copy of the features: one is made only
  when the application asks for `features` or the export), GeoArrow tables (their position column converted in place),
  the point clouds' points, the vector tiles of another grid, the rasters' plans. Only single points cross one at a
  time: a coordinate shown or typed, a click, a grid's lines.
- A point's two numbers come back in the module's memory (`out`), with no allocation.

Measured before the change (2026-11-18, Chrome 137 headless, ns a point): Lambert-93 forward 29 in TypeScript
against 44 batched; inverse 500 against 374; UTM 20 N forward 206 against 166, inverse 662 against 450. The module's
inverse (Karney's Newton steps from the conformal latitude, two or three) and transverse Mercator are faster than the
TypeScript was; the conic forward, all transcendental functions, is the one path where JavaScript's `Math` was quicker.

The meridians' convergence is computed exactly by the crate (`convergence_and_scale`: θ on a cone, the derivative of
Krüger's series on a transverse plane): the flat views turn by it, the SDK's `gridNorth` returns it for a built-in CRS
(a step of the grid either side, on the ellipsoid, for one plugged), the command line turns panoramas by it.

### The geoid's coverage

`crates/domain/geodesy/src/geoid.rs` holds the IGN's grids, described by their manifest (`data/geoid/grids.json`: a grid added or replaced without code, [changing the geodesy](./geodesy#adding-or-replacing-a-geoid-grid)): RAF20 for mainland France (every fourth node, within 0.33 m of
the full grid) and those of the Antilles, French Guiana, Réunion, Mayotte and Saint Pierre and Miquelon
([#498](https://github.com/IGNF/isard/issues/498)), each node stored as its difference from its neighbours, its edge
value held a degree past the grid then faded to 0 over three; 0 elsewhere (French Polynesia, New Caledonia, the
TAAF have no grid here). The IGN's relief gives altitudes, 3D Tiles and GPS ellipsoidal heights: the geoid's height
(some 45 to 50 m in mainland France, −40 m in the Antilles) puts both on one surface, in the map (`geoid::height`) and
before it (`isard heights`). The coverage and accuracy of each grid: [the French geoid](../guide/basemaps#the-french-geoid).
