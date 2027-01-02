# Trades, and where their code lives

isard is meant to be kept up for ten years or more, by many people of many trades: a geodesy team, someone who knows a
data format, a cartographer, someone who knows rendering. Each of them should find their trade in one place, under the
same name everywhere, and change it without knowing the rest. This page states the rules the repository is organized
by, with why each one is there and what keeps it true; then the table of the trades; then, subject by subject, the
files that compute, draw and expose each. The [architecture](../architecture) says how the parts talk.

Why isard is built this way, against what other engines do, is in [the architecture decisions](./decisions).

## The rules

### 1. Performance above everything

Nothing gets slower: no data path, frame or load, measured against `main` before a change merges (`bun run perf:main`, the
first frame, `bun run profile` when a number moves; [Performance](../guide/performance)). A cost in bytes can be
accepted on purpose, written down where the budget is raised (`scripts/build/modules.ts`, its reason); a cost in time
cannot. A change that cannot keep its numbers is reported with them, not merged.

**Why.** Speed and lightness are what isard is for: a map that stutters while dragged is a map nobody uses, whatever
else it does. Bytes are paid once, at the load, and can be traded against a feature knowingly; time is paid on every
frame by every user, and small losses accumulate unseen until a release is slow and no single change is to blame.
Every other rule below is followed only in a form that costs no time: one implementation of the projections, say,
was adopted because the batched calls were measured no slower ([The projections, once](#the-projections-once)).

**What keeps it true.** On a pull request that touches the Rust, the Performance workflow runs the crates' benchmarks on
main and on the branch, on the same runner, and compares the tiles a view asks for and the draws of a small scene. It
writes what differs in the job's summary, and blocks nothing: a shared runner is noisy. Frames, GPU time and loading need
a real machine: whoever changes the drawing, the workers or the data path measures them there with `bun run perf:main`,
and the review reads the numbers
([Before merging](https://github.com/IGNF/isard/blob/main/CONTRIBUTING.md#before-merging-into-main)). The build fails
when a WebAssembly module, the package's modules or a worker grows past its budget.

### 2. The crates follow the layers

Rust's crates are cut by layer, not by trade: **`isard-geodesy`**, **`isard-map`** (`crates/domain/map`: the camera, the
map's time, the order of its layers) and **`isard-layers`** (`crates/domain/layers`: the data the map displays, their
state and what they prepare each frame), pure (no GPU, no browser, no I/O: their draws are lists, their GPU memory
handles); **`isard-graphic-engine`** and **`isard-data`** (`crates/technique/`), which draw and hold features without
knowing the trades' rules (the engine holds the shaders of a few, the viewshed's or the flows':
[why](./decisions#shaders)); **`isard-rhi`** (`crates/systems/rhi`), the interface of the GPU and its backends, wgpu and Metal,
on which the graphic engine's renderer draws the same lists and the same WGSL, the Metal one never depending on wgpu
([#529](https://github.com/IGNF/isard/issues/529)); **`isard-system`** (`crates/systems/system`), the ports to the rest
of the outside (the clock, the tasks, the network, the images) and their implementations, a browser's and a native
one. What builds on the crates is above them: the page's engine and the other WebAssembly modules (`bindings/`), the
command line and the native application (`apps/`).

A trade is a folder of `isard-layers`, and has a crate of its own for one of three reasons:

- it is **owned separately**, kept pure and self-contained: `geodesy`;
- it is **not data the map displays**: `analysis` computes on the scene (visibility, the wind through streets),
  `services` asks a server one question and reads its answer. With `isard-widgets`, the logic of the controls, they are
  used without a layer, and `isard-layers` does not import the services nor the widgets;
- it is **loaded separately**, so that only the maps that use it fetch its WebAssembly module: this makes a crate of
  `bindings/` over `isard-layers`, never a crate of the trade (`bindings/README.md`, "Adding a module").

There are no small crates such as an `isard-networks`.

The layers and the map are pure (no I/O either: their state and draws given what arrived, tested in milliseconds);
what makes things arrive is their host, behind ports a browser or a native app implements. `scripts/lint/dependency-rule.ts`
keeps the GPU and the browser out of them (`PURE`), `scripts/lint/crate-borders.ts` the files and the network. The pictures both renderers draw of the same scenes are the
native application's tests (`apps/native/tests/`).

An **application** (`apps/<name>`, `isard-native`) is a host, not a layer: it may depend on the layers, nothing
depends on it, and it holds no computation a layer could test. What it would compute (a tile's polygons cut, a
label's text shaped, the tiles in view) goes to the crates of `crates/`, and the application keeps
its window, its requests and its choices (the sources, the layers shown).

**Why.** Cargo enforces dependencies between crates only, so the boundaries that must hold for years are crate
boundaries, and the one that matters most is between the computations and the GPU. Kept so, replacing WebGPU in ten
years by something else means rewriting one crate, the renderer, against the same computations and their tests;
were the GPU's types spread through the crates, a renderer change would touch them all. A crate per trade would cost
build time, versions and boilerplate for no boundary that needs a compiler; a crate where loading differs means a map
without point clouds or weather never downloads their code, and a crate owned by a geodesy team can be changed,
tested against PROJ and released by them without knowing the engine ([Changing the geodesy](./geodesy)).

A WebAssembly module keeps its name when the crate that builds it changes: `isard_grid_bg.wasm` is built by
`bindings/fields`. A module's name is its URL: an application serves the files, points the map at them (`assetsUrl`,
`gridWasmUrl`…) and caches them, and a renamed module would break those deployments for nothing the reader of the code
gains.

**What keeps it true.** `scripts/lint/dependency-rule.ts`, in `bun run lint` (rule 7), which also forbids the pure crates
the applications; `scripts/lint/crate-borders.ts`, which fails on a layer or the map importing the services or the
widgets; the size budgets, which fail the build when a module loaded on demand grows into the engine's.

### 3. The folders follow the trades, with the same names everywhere

Inside each layer, the code is cut by trade, in a folder named after it, the same English name in every layer: the page's
engine's exports `bindings/engine/src/<trade>`, the SDK's `packages/typescript/src/<trade>/` and its tests'
`packages/typescript/test/<trade>/`. `isard-layers` names a module after the data it displays (`xyz`, `vector_tiles`,
`fields`…), and `scripts/lint/trades.json` says which trade each one is. The trades are geodesy, services, data, networks, relief, weather, lidar, city,
cartography, imagery, defense and analysis ([the table](#the-trades)).

**Why.** Cut by technical role (the decoders, the layers, the map's parts…), one trade is spread over as many folders,
and a newcomer has to know the engine's structure to find the vector tiles. Cut
by trade, a cartographer opens `cartography/`, in the SDK as in the page's engine, and finds its sources, decoders, layers and
the parts of the map that serve it, with its tests in the folder of the same name; a trade is owned through one path,
which a code owners' file, a review or a workshop can name. The tests are in folders of the same names, so that they
are found from the code.

**What keeps it true.** `scripts/lint/trades.ts`, in `bun run lint`: every folder of `src/` and `test/`, and every module of
`crates/domain/layers/src/`, is a trade of `scripts/lint/trades.json` or of the base, and every trade's folder exists.

### 4. The base holds only what every trade uses

Besides the trades, the SDK has a base: the map's shell (`map.ts`, `map/`: the frame loop, the events, the engines, the
canvas, the layer stack, the workers' pool), the layers' base (`layers/`), the entries of
`isard/ui` (`ui/`: the widgets themselves are `packages/ui`), the
bindings (`react/`, `bind/`, `element.ts`), the workers' entry points (`workers/`: each job of the workers
lives in its trade's `worker/` folder, `cartography/worker/`, `city/worker/`, as does each task of the task workers,
`lidar/worker/` and `weather/worker/` included), the decoding
plumbing (`decoding/`: the tasks' protocol, the page's pool, the worker's runner), the style expressions every layer evaluates
(`style/`), the helpers (`util/`), the entry points at the root of `src/`. One more folder is the base because it
belongs to no trade:
`generated/`, what the build generates: the classes and options declared in Rust, and every module's bindings (`wasm/`).
A file used by several trades goes to the base, or to `data/` when it is a format. In Rust, what every trade uses is
mostly in crates of its own: the camera and the tiles in view (`crates/domain/map/src/camera/`), the reading of what
`GeoMap.report` recorded (`crates/domain/map/src/report.rs`), and in `crates/technique/graphic-engine/src/` the tiles'
loading (`streaming`), the raster tiles' pool and its page tables (`renderer/pages`: the ground's imagery, the relief
and the draped layers share it), the draw list (`renderer/frame`) and picking (`renderer/picking`). In `isard-layers`,
the base is
`backdrop` (the sky and the body), `custom` (an application's own layer), `maplibre_style` (the style expressions, the
known styles), `tile_template` (the URL of a tile from its source's template) and `layered_map` (what assembles the
trades' layers for a host: it imports them, none imports it).

**Why.** A base that takes what does not fit elsewhere becomes a catch-all, where every trade depends on everything and
no one owns anything.
Holding only what every trade uses, it stays small and stable, and the code of a trade stays in the trade.

**What keeps it true.** The list of the base's folders is in `scripts/lint/trades.json`, so a new folder is a reviewed
decision; the review asks of a file put there which trades use it.

### 5. The dependencies between trades are declared, without cycles

A trade may import another only as `scripts/lint/trades.json` declares (`uses`): cartography uses city for its extruded
buildings and its trees, city uses data for its features. Geodesy is declared like any other; only the base needs no
declaration. The declared graph has no cycle.

**Why.** Undeclared, the imports between trades grow both ways until no trade can be understood, tested or replaced
without the others: the same tangle as one folder, spread over twelve. Declared, the graph says which trades a change
can reach, which a newcomer can ignore, and what a trade needs to be loaded or moved on its own; without cycles,
the trades can be read, built and tested from the bottom up.

**What keeps it true.** `scripts/lint/trades.ts` reads every import between the trades' folders of `src/` and fails on an
undeclared one or a cycle, naming the file; between the trades' crates, the same of their `Cargo.toml` dependencies (a
crate is a trade's when it is among the trade's Rust places). In `crates/domain/layers/src/`, it reads the
`crate::<module>` paths and the trades' crates (`isard_geodesy`; the tests' left out), and fails on an import between two
trades that is not declared, and on a cycle between modules. An import that would close a cycle between trades cannot be
declared: it is listed in `trades.json` (`cyclesLeft`), with its reason, until the code moves. The list is empty.
The relief depends on cartography, never the other way: its elevation tiles are raster tiles, asked, kept and cut as the
others are (`xyz`), as MapLibre's `raster-dem` source extends its `raster` one. A helper or fixture of the tests' `shared/` used by one folder only fails too: its place is there.

### 6. Each crate in Cargo's layout, the tests beside their trade

A crate holds `src/`, its unit tests inline at the end of the module they test (`#[cfg(test)] mod tests { … }`),
`tests/` for the integration and acceptance tests through its public API (those that read the repository's shared
fixtures, `tests/fixtures/crs.json` and `geoid.json`, or an example's data: the geodesy's against
PROJ), `benches/`, and `data/` for the crate's own data and fixtures (the geoid's grids, the tiles and point cloud
chunks its tests decode, the native frames' pictures). The fixtures several crates read, or the Rust and the
TypeScript, are at the repository's root (`tests/fixtures/`). The SDK's tests are in `packages/typescript/test/<trade>/`, the base's in the folder of the
same name, the helpers and fixtures they share in `test/shared/`.

**Why.** One layout everywhere means a reader knows where a crate's tests, benchmarks and data are before opening it,
and a tool (the checks, an editor, `cargo`) finds them without being told. Unit tests at the end of their module, as
Rust has them, are read and changed with the code they test; integration tests through the public API catch what a
change of the internals breaks for the callers.

**What keeps it true.** `bun run lint` fails, for the crates of `crates/` and `bindings/` and the Rust applications of `apps/`, on a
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
`cargo tree`, every target and every feature. The browser is reached from two crates only, each behind an optional
feature: `isard-system` (`web`) and `isard-rhi` (`wgpu`).

### 8. A notion has one place, or two halves in two places

Many notions have a "what" (the rules, the data) and a "how" (the drawing, the computation). Each half has one place, so
that neither is written twice:

| Notion | Domain: what, by which rules | Technique: how |
|---|---|---|
| Text | `isard-layers::labels`: what to label, the rules along lines, priorities, the glyph ranges read | `scene::text`: shaping; `renderer`: the glyphs' atlas, the collisions on screen |
| Relief | `isard-layers::relief`: altitudes, the geoid, which pages hold altitudes | `renderer`: the page cache and its page tables, draping |
| MapLibre style | `isard-layers::maplibre_style`: the style read, its expressions, filters, sprites | `isard-data::style`: the values per primitive; `renderer`: their packing into texels |
| Backdrop | `isard-layers::backdrop`: the body, its atmosphere, what a view shows of it | `renderer::backdrop`: the sky, the space and the sphere drawn |
| Shadows and night | `isard-map::time::sun`: where the sun stands; `isard-map::camera::sunlight`: its direction, colors and view | `renderer::shadows`: the depths and the darkening |
| An application's WGSL layer | `isard-layers::custom`: its anchor | `renderer::custom`: its material, its buffers, its draw |
| Fields (wind, currents) | `isard-layers::fields`: the field and its meaning; `isard-data::grids`: its values | `scene::flow`: the particles |
| Budgets | none | `streaming`: requests, memory, uploads; `renderer`: the labels' placement |
| A service, or a source | `isard-services` for a question and its answer; `isard-layers` for what the map displays continuously | none |
| Widgets | `isard-widgets`: what they show, computed | none: the entry points draw them |
| Formats | in the module of their data type (MVT, COPC, `tileset.json`, GRIB2, the tile archives) | `formats` for those without a map's meaning (glTF, COLLADA, meshopt, Draco, KTX2, TIFF, NITF's blocks, protobuf, SQLite); `isard-data::features::formats` for the feature exchange formats |

A draw list only one layer makes is made in that layer (a point cloud's, a 3D Tiles layer's, the lines'), with the
uniforms its shader reads; what several layers share, the materials, the shaders, the meshes and the kernels stay in
the graphic engine.

Inside a crate, where the compiler checks nothing, the same direction holds: in the graphic engine, `formats` and
`spatial` import no other module, `scene` only `formats`, `streaming` only the tree (`spatial`); in the domain,
`isard-map` imports neither the layers, the services nor the widgets.

**Why.** A notion written twice drifts apart unseen; one that mixes its rules with its drawing cannot be changed by
the person of the trade without the engine, nor the engine replaced without the trade.

**What keeps it true.** The review (the skill `place-the-code` gives the questions to ask, in order);
`scripts/lint/dependency-rule.ts` for the direction between levels, `scripts/lint/crate-borders.ts` between the modules of
the graphic engine and between the domain's crates, `scripts/lint/trades.ts` between the modules of `isard-layers`.

## The trades

One table for every layer, made from `scripts/lint/trades.json` (`bun scripts/lint/trades.ts --write`; `bun run lint` fails when
it differs). "Uses" are the trades a trade may import; "Rust" is where its code lives, a folder of `crates/domain/layers/src` named after
the trade when it has one there.

<!-- trades: made by `bun scripts/lint/trades.ts --write` from scripts/lint/trades.json -->

| Trade | What it holds | TypeScript | Rust | Uses |
|---|---|---|---|---|
| **geodesy** | Reference systems, projections and their convergence, the geoid, MGRS | `src/geodesy/` | `crates/domain/geodesy` | — |
| **services** | Remote services, one question and one answer each: geocoding, routes and isochrones, altitudes at points, catalogs (WMTS capabilities, OGC API collections); the Géoplateforme's by default | `src/services/` | `crates/domain/services` | — |
| **data** | Features and the exchange formats: GeoJSON, GeoArrow and columns, Shapefile, KML, GPX, CSV, TopoJSON, WKB, MVT, WFS; the feature layers | `src/data/` | `crates/domain/layers/src/feature_layers`, `crates/domain/layers/src/mvt` | geodesy |
| **networks** | Networks and their flows of traffic | `src/networks/` | `crates/domain/layers/src/networks` | data |
| **relief** | Elevation models, DTED, the relief composed of several sources, ground shaders | `src/relief/` | `crates/domain/layers/src/relief` | cartography, data, geodesy |
| **weather** | A model's grids (GRIB2, NetCDF), the wind, the particles carried by a flow | `src/weather/` | `crates/domain/layers/src/fields` | analysis, cartography, data, geodesy |
| **lidar** | Point clouds (COPC, LAZ, EPT, Potree): their formats, their layer, a point picked | `src/lidar/` | `crates/domain/layers/src/lidar` | cartography, data, geodesy |
| **city** | Buildings and the 3D city: extrusions and roofs, 3D Tiles, IFC, glTF and COLLADA models, trees, volumes | `src/city/` | `crates/domain/layers/src/city` | data, geodesy, networks |
| **cartography** | Basemaps: raster sources (WMTS, TMS, COG, NITF, PMTiles, MBTiles, GeoPackage, OGC API tiles), rasters in another grid, vector tiles, labels, the Géoplateforme, the grids drawn on the map | `src/cartography/` | `crates/domain/layers/src/coordinate_grids`, `crates/domain/layers/src/labels`, `crates/domain/layers/src/vector_tiles`, `crates/domain/layers/src/xyz` | city, data, geodesy, services |
| **imagery** | Panoramas, photos, Panoramax, videos and their KLV, images thrown from where they were taken | `src/imagery/` | `crates/domain/layers/src/imagery` | city, geodesy |
| **defense** | Military symbols and tactical graphics (isard/military) | `src/defense/` | `crates/domain/layers/src/defense` | cartography, data, geodesy |
| **analysis** | Lines of sight, viewsheds, clipping volumes, the wind through a city's streets | `src/analysis/` | `crates/domain/analysis` | geodesy |
| *base* | What every trade uses: the map's shell, the layers' base, the entries of the widgets (`packages/ui`), the bindings, the workers, the style expressions, the decoding plumbing, the helpers | `src/bind/`, `src/decoding/`, `src/generated/`, `src/layers/`, `src/map/`, `src/react/`, `src/style/`, `src/ui/`, `src/util/`, `src/workers/`, the files at the root of `src/` | `crates/domain/layers/src/backdrop.rs`, `crates/domain/layers/src/custom`, `crates/domain/layers/src/layered_map`, `crates/domain/layers/src/maplibre_style`, `crates/domain/layers/src/style_json.rs`, `crates/domain/layers/src/task_words.rs`, `crates/domain/layers/src/tile_template.rs` | |

<!-- trades: end -->

A trade added: its entry in `scripts/lint/trades.json`, its folders, then `bun scripts/lint/trades.ts --write`. A dependency
added between two trades: its `uses`, said and reviewed in the pull request, never one that closes a cycle (what both
need goes to the lower trade, or to the base when every trade uses it).

## By subject

A question of geodesy, projections or labels usually has three answers: the computation, in a pure crate; the drawing, in
the trade's layer and the renderer; the API and the data, in the trade's folder of the package. The domain's
computations also run before the map, in the command line (`apps/tools`).

The Rust paths below are from the repository's root; the TypeScript ones, without a folder of the root before them, from
`packages/typescript/src/`. The files under `generated/` are generated from the Rust declarations (`bun run api`): all
of them are there, under the trades' folder names, none written by hand is, and they are not in git.

### Geodesy and the geoid

- **Computation**: `crates/domain/geodesy/src/body.rs` (the bodies' ellipsoids: WGS 84, the Moon, Mars; ECEF to
  longitude, latitude and height, the east-north-up axes), `crates/domain/geodesy/src/geoid.rs` (the IGN's grids,
  `geoid::height`; the grids described in `crates/domain/geodesy/data/geoid/grids.json`, read by
  `crates/domain/geodesy/build.rs`), `crates/domain/layers/src/relief/altitudes.rs` (the relief's altitudes raised to
  the ellipsoid).
<<<<<<< HEAD
- **Drawing**: `crates/domain/layers/src/relief/layer.rs` (the relief's tiles),
  `crates/domain/layers/src/city/tiles3d/layer/load.rs` (a 3D Tiles tile in altitudes raised under its anchor),
=======
- **Drawing**: `crates/domain/layers/src/relief/source.rs` (the relief's tiles),
  `crates/domain/layers/src/city/tiles3d/layer/requests.rs` (a 3D Tiles tile in altitudes raised under its anchor),
>>>>>>> cut-draws
  `crates/domain/layers/src/lidar/copc.rs`.
- **API and data**: `relief/geoid.ts` (`map.geoidHeight`), the `geoid` option of `generated/city/tiles3d.ts` and
  `generated/lidar/pointclouds.ts`, `cartography/geoplateforme.ts`; the guide: [the relief and the
  geoid](../guide/basemaps).
- **Before the map**: `apps/tools/src/geojson.rs` and `apps/tools/src/warp.rs` (`isard heights`: a GeoJSON's or a
  GeoTIFF's heights).

### Projections and CRSs

- **Computation**: `crates/domain/geodesy/src/projection/conic.rs` (Lambert-93, the CC zones, the polar stereographic
  grids: `Conic`), `crates/domain/geodesy/src/projection/transverse.rs` (the UTM zones and the overseas grids, Krüger's
  series), `crates/domain/geodesy/src/projection.rs` (`Projection`: either, by EPSG code),
  `crates/domain/geodesy/src/crs.rs` (the CRSs by name, longitudes and latitudes and Web Mercator with them),
  `crates/domain/geodesy/src/file_crs.rs` (the CRS a file says it is in: its WKT, a proj4 definition, an EPSG name; a
  `.prj`'s CRS), `crates/domain/geodesy/src/proj4.rs`, `crates/domain/geodesy/src/wkt.rs`,
  `crates/domain/geodesy/src/mgrs.rs` (UTM and MGRS); the flat views' planes round their center in
  `crates/domain/map/src/camera/conic.rs`, `crates/domain/map/src/camera/transverse.rs` (its series for the GPU) and
  `crates/domain/map/src/camera/plane.rs` (`PlaneFrame`).
- **Drawing**: `crates/technique/graphic-engine/src/shaders/shared/view.wgsl` (a point placed on the projection's plane:
  `project_up`, `isard_series_offset`), `crates/domain/map/src/camera/uniforms.rs`.
- **API and data**: `generated/geodesy/geodesy.ts` (the class `Crs`, `getCrs`, `registerCrs`, UTM and MGRS; from
  `bindings/geodesy` and `bindings/geodesy-texts`), `geodesy/wkt.ts` (`crsOfWkt`), `data/reproject.ts` (`reproject`),
  `projections.ts` (the entry point `isard/projections`); the rasters of another grid
  (`crates/domain/layers/src/xyz/reprojection.rs`) and its vector tiles
  (`crates/domain/layers/src/vector_tiles/regrid.rs`); the guides: [projections](../guide/projections),
  [Lambert-93](../guide/lambert93).
- **Before the map**: `apps/tools/src/geojson.rs` (`isard reproject` of GeoJSON), `apps/tools/src/raster.rs` and
  `apps/tools/src/warp.rs` (of a GeoTIFF), `apps/tools/src/proj.rs` and `apps/tools/src/geoid_check.rs`
  (`isard proj-check`: `tests/fixtures/crs.json` and `tests/fixtures/geoid.json` made again with PROJ); the guide:
  [data prepared before the map](../guide/prepare).

### Orientation and the meridians' convergence

- **Computation**: `crates/domain/geodesy/src/projection.rs` (`convergence_and_scale`: the meridians' convergence and
  the scale factor of each projection), `crates/domain/geodesy/src/orientation.rs` (`Attitude::true_north`: a vehicle's
  attitude turned from a grid's north), `crates/domain/map/src/camera/plane.rs` (`PlaneFrame::axes`: the east and north on
  a flat view's plane), `crates/domain/map/src/camera/frames.rs` (the ECEF and east-north-up frames placed in the view).
- **Drawing**: `crates/technique/graphic-engine/src/shaders/shared/view.wgsl` (a conic plane turned by the convergence
  at its center), `crates/technique/graphic-engine/src/shaders/layers/models.wgsl` (`enu_at`: a model's axes turned by it).
- **API and data**: `generated/geodesy/geodesy.ts` (`gridNorth`: a CRS's north as a bearing, behind `map.gridNorth`);
  `crates/domain/layers/src/coordinate_grids/` computes the grids that `cartography/coordinate-grids.ts` draws;
  `crates/domain/layers/src/imagery/` turns a vehicle's attitude to true north; `city/worker/ifc.ts` places a building.
- **Before the map**: `apps/tools/src/panoramas.rs` (`isard attitudes`: a vehicle's panoramas to longitudes, latitudes
  and true north).

### Camera

- **Computation**: `crates/domain/map/src/camera.rs` and `crates/domain/map/src/camera/` (the globe, the plane, the first
  person, `fit`, the clearance over the relief), `crates/domain/map/src/navigation.rs` and
  `crates/domain/map/src/navigation/` (`controls`: the gestures, the keys, the wheel's easing, the inertia; `flight`:
  `easeTo` and `flyTo`; `requests`: the application's camera requests, read once a frame),
  `crates/domain/map/src/camera/tiles.rs` (the tiles in view the camera measures),
  `crates/domain/map/src/camera/visible.rs` (what a layer over the ground reads of the view),
  `crates/technique/graphic-engine/src/renderer/overlay.rs` (positions relative to an origin, for the GPU's 32-bit floats).
- **Drawing**: `bindings/engine/src/camera.rs` (set, moved, following the relief), `bindings/engine/src/engine/view.rs`
  (the frame's view, written once a frame).
- **API and data**: `generated/map.ts` (`getCamera`, `setCamera`, `easeTo`, `flyTo`, `fitBounds`…, from
  `crates/domain/map/src/navigation/api.rs`), `map/gestures.ts` (reads the mouse, touch and keyboard events and hands
  the raw values over), `util/geo.ts` (Web Mercator on the page and in the workers).
- **From the command line**: `apps/tools/src/tiles.rs` (`isard tiles`: the tiles a camera chooses).

### Styles and labels

- **Computation**: `crates/domain/layers/src/maplibre_style/` (a MapLibre style evaluated as MapLibre does:
  `tests/fixtures/maplibre-style.json`), `crates/technique/data/src/style.rs` (a feature's style per primitive),
  `crates/technique/data/src/style/layer.rs` (a layer's rule, the zoom stops),
  `crates/technique/graphic-engine/src/renderer/feature_tables.rs` (the style texels of the feature layers),
  `crates/domain/layers/src/labels/placement.rs` and `crates/domain/layers/src/labels/placement/` (the labels laid out and
  placed: `tests/fixtures/label-placement.json`), `crates/technique/graphic-engine/src/renderer/collisions.rs` (the boxes
  on screen tested in one grid), `crates/domain/layers/src/labels/glyphs.rs` (the glyph ranges read:
  `tests/fixtures/glyphs.json`), `crates/technique/graphic-engine/src/scene/text.rs` (a text shaped).
- **Drawing**: `crates/domain/layers/src/labels/layer.rs` (the labels' tables, quads and fades, without a GPU),
  `bindings/engine/src/cartography/symbols.rs` (the page's API, the atlases),
  `crates/technique/graphic-engine/src/shaders/layers/symbols.wgsl` (glyphs from signed distance fields, icons).
- **API and data**: `generated/cartography/symbols.ts` (`addSymbols`, from `crates/domain/layers/src/labels/api.rs`)
  over `cartography/symbols.ts`, `cartography/glyphs.ts`, `cartography/icons.ts`, `style/values.ts` (a style's values
  for the features the page lists); the pages: [styling](../layers/styling), [labels](../layers/labels).

### Rasters

- **Computation**: `crates/domain/layers/src/xyz/archive/` (the tiles of a PMTiles archive, an MBTiles file or a
  GeoPackage), `crates/domain/layers/src/xyz/cog.rs` over `crates/technique/graphic-engine/src/formats/tiff.rs`,
  `crates/domain/layers/src/xyz/nitf.rs` over `crates/technique/graphic-engine/src/formats/nitf.rs`,
  `crates/domain/layers/src/xyz/reprojection.rs` (a raster in another grid: each Web Mercator tile planned from the
  source's tiles), `crates/domain/layers/src/xyz/geoplateforme.rs` (the Géoplateforme's templates and its Lambert-93
  matrix sets).
- **Drawing**: `crates/domain/layers/src/xyz/tiles.rs` (the tiles streamed by the view, on
  `crates/domain/map/src/ground/pyramid.rs`), `crates/domain/layers/src/xyz/layer.rs` (their requests and uploads),
  `crates/domain/layers/src/xyz/source_images.rs` (the source images of another grid's tiles),
  `crates/technique/graphic-engine/src/renderer/pages/slots.rs` (a tile of another grid drawn into its slot, the masks),
  `crates/domain/layers/src/xyz/caps.rs` (the polar caps), `bindings/engine/src/cartography/raster.rs` (the page's API).
- **API and data**: `generated/cartography/raster.ts` (from `crates/domain/layers/src/xyz/api.rs`) over
  `cartography/raster.ts` (where a layer's tiles come from), `cartography/archives.ts` (`pmtiles://`, `mbtiles://`,
  `gpkg://`, `cog://`, read by `bindings/archives`), `cartography/nitf.ts` (`bindings/nitf`); the page:
  [rasters](../layers/rasters).

A new raster format: its reader in Rust, bounds-checked, in `crates/technique/graphic-engine/src/formats/` (the bytes) and
its tiles in `crates/domain/layers/src/xyz/` (its grid, its URL scheme), as the GeoTIFF's above, exported by a module of
`bindings/`; in TypeScript only what loads that module and asks a worker for a tile (`cartography/archives.ts`, the
skill `add-a-worker-message`). A raster on its own grid gives the engine that grid (`cartography/raster.ts`,
`engineGrid`), which plans and draws its tiles as any other grid's. Its contract test and a small fixture in the crate's
`tests/`; its section in [rasters](../layers/rasters).

### Geometry

- **Computation**: `crates/technique/graphic-engine/src/scene/` (`shapes`: polygons triangulated and cut along a grid;
  `pieces`, `polylines`: lines; `fill_heights`: how high a square's fills reach over the relief; `clip`: rings and lines cut to
  a tile; `simplify`), `crates/domain/layers/src/city/extrusion.rs` (extrusions and their roofs),
  `crates/domain/layers/src/networks/` (a network's levels of detail, its style),
  `crates/domain/layers/src/vector_tiles/` (a vector tile read, styled, cut and made ready for the GPU in one task, for
  the workers and a native host alike).
- **Drawing**: `crates/technique/graphic-engine/src/renderer/tiles.rs` (the vector tiles' buffers and draw list),
  `crates/domain/layers/src/city/extrusion/layer.rs`, `crates/domain/layers/src/city/volumes.rs`,
  `crates/domain/layers/src/networks/layer.rs`, `crates/domain/layers/src/vector_tiles/drawn.rs` (each layer's state, draw
  list and resources), `crates/technique/graphic-engine/src/renderer/overlay.rs` (the anchor of a layer over the ground, its
  page tables), `bindings/engine/src/data/features/`, `bindings/engine/src/city/`,
  `bindings/engine/src/cartography/vectors.rs` (the page's API).
- **API and data**: `data/features.ts` and `generated/data/features.ts` (from
  `crates/domain/layers/src/feature_layers/api.rs`), `city/extrusions.ts`, `city/volumes.ts`,
  `cartography/vectors.ts`, `cartography/worker/vectors.ts` (a vector tile prepared by the vector tiles module, copied out
  to the page), `data/columns.ts` and `data/geoarrow.ts`; the exchange formats are read in Rust,
  `crates/technique/data/src/features/formats/`.
- **From the command line**: `apps/tools/src/draws.rs` (`isard draws`: the scene's draw lists and the frame's walk,
  without a GPU).

### 3D Tiles, models and point clouds

- **Computation**: `crates/domain/layers/src/city/tiles3d/` (`tileset`, `volume`, `implicit`: a tileset, its bounding
  volumes and implicit tiling read; `source`: its tiles as the tree the streaming traverses; `content`: b3dm, i3dm, cmpt,
  pnts, glb; `metadata`: the features' properties), `crates/technique/graphic-engine/src/formats/` (glTF, SOG, meshopt,
  Draco, KTX2, the images compressed for the GPU), `crates/technique/graphic-engine/src/scene/rig.rs` (a model's pose),
  `crates/domain/layers/src/lidar/` (`copc`, `ept`, `potree`, `las`, `laz`, `points`: a node's points decoded; `source`: a
  cloud's cells as a tree; `style`: the default classes and ramp), `crates/domain/map/src/camera/volumes.rs` (a volume's
  error on screen).
- **Drawing**: `crates/domain/layers/src/city/tiles3d/layer.rs` (the 3D Tiles layer, its requests and its uploads),
  `crates/domain/layers/src/city/tiles3d/layer/draw.rs` (its draws),
  `crates/technique/graphic-engine/src/renderer/splats.rs` (the Gaussian splats' order and projection),
  `crates/domain/layers/src/city/models.rs`, `crates/domain/layers/src/city/models/layer.rs` and
  `crates/technique/graphic-engine/src/renderer/models.rs` (the models' instances),
  `crates/technique/graphic-engine/src/renderer/meshes.rs` and `crates/technique/graphic-engine/src/renderer/images.rs`
  (a decoded mesh and its images uploaded), `crates/domain/layers/src/city/placed.rs` (the trees, street lamps and
  furniture of a vector tile: `tests/fixtures/placed.json`), `crates/domain/layers/src/lidar/layer.rs`,
  `crates/domain/layers/src/lidar/layer/draw.rs` and `crates/technique/graphic-engine/src/renderer/edl.rs` (the points,
  Eye-Dome Lighting), `bindings/engine/src/city/` and `bindings/engine/src/lidar.rs` (the page's API).
- **API and data**: `generated/city/tiles3d.ts` over `city/tiles3d.ts`, `generated/city/models.ts` and
  `city/model-numbers.ts`, `generated/lidar/pointclouds.ts`, `decoding/tasks.ts` (the task workers' protocol),
  `decoding/task-pool.ts` (the page's pool), `decoding/task-runner.ts` (a task run by its name),
  `city/worker/tiles3d.ts` (the task itself).
- **From the command line**: `apps/tools/src/inspect/tiles3d.rs` and `apps/tools/src/inspect/lidar.rs`
  (`isard inspect`: a tile, a LAS, LAZ or COPC file as the crates read it).

### Analyses

- **Computation**: `crates/domain/analysis/src/visibility/viewshed.rs` (the observers, their views),
  `crates/domain/analysis/src/visibility/sight.rs` (a line of sight and the relief's profile under it),
  `crates/domain/analysis/src/visibility/clip.rs` (the clipping volume placed in a view's frame),
  `crates/domain/analysis/src/visibility/clip/handles.rs` (its edges and handles on the screen, what dragging one changes).
- **Drawing**: `crates/technique/graphic-engine/src/renderer/viewshed.rs` and
  `crates/technique/graphic-engine/src/shaders/analysis/viewshed/` (a depth cube per observer, its comparison, the tint),
  `crates/domain/analysis/src/visibility/viewshed/drawn.rs` and `crates/domain/analysis/src/visibility/sight/drawn.rs` (their
  state), `crates/technique/graphic-engine/src/renderer/outlines.rs` (the lines of sight).
- **API and data**: `generated/map.ts` (from `crates/domain/analysis/src/visibility/api.rs`), `analysis/sight.ts`,
  `analysis/clip-volume.ts` (the volume's handles drawn and dragged).

### Panoramas and images in the scene

- **Computation**: `crates/domain/layers/src/imagery/` (`klv`: a video's KLV metadata and its cameras; `panorama`: the
  cameras, their intrinsics and distortion; `projector`: an image thrown from where it was taken; `panoramax`),
  `crates/domain/map/src/camera/observer.rs` (where a projector or a viewshed looks from).
- **Drawing**: `crates/technique/graphic-engine/src/renderer/projections/` (`panorama`, `projectors`, `quads`) and
  `crates/technique/graphic-engine/src/shaders/media/`; `bindings/engine/src/imagery.rs` (the page's API).
- **API and data**: `imagery/panoramas.ts`, `imagery/scene-images.ts` (the page's side of `addPanoramas`,
  `addProjectedImage` and `addVideo`, declared in `crates/domain/layers/src/imagery/api.rs`); the guide:
  [street view](../guide/streetview).

### Weather

- **Computation**: `crates/domain/layers/src/fields/` (`grib`, `netcdf`, `ccsds`: a model's files read into grids),
  `crates/technique/data/src/grids.rs`, `crates/domain/map/src/time/dates.rs` (their CF times),
  `crates/domain/analysis/src/street_wind.rs` (the wind round a city's buildings) and
  `crates/domain/layers/src/fields/street_wind.rs` (its layer and its task),
  `crates/technique/graphic-engine/src/scene/flow.rs` (the particles carried by a field).
- **Drawing**: `crates/technique/graphic-engine/src/renderer/flow.rs` (the trails),
  `crates/domain/layers/src/fields/layer.rs` (the layer, what the camera sees),
  `crates/technique/graphic-engine/src/shaders/layers/flow.wgsl`, `bindings/engine/src/weather/` (the page's API).
- **API and data**: `generated/weather/flow.ts` (`map.addFlow`, `map.readGrids`, `map.windFields`, from
  `crates/domain/layers/src/fields/api.rs`), `generated/weather/street-wind.ts` (`map.addStreetWind`),
  `crates/domain/layers/src/fields/task.rs` (a file's grids read on the workers, through `bindings/fields`); the page:
  [flows](../layers/flows).
- **From the command line**: `apps/tools/src/inspect/weather.rs` (`isard inspect`: a GRIB2 or NetCDF file's grids).

## Choices, and why

### The projections, once

Lambert-93, the CC zones, UTM and the polar grids are written once, in Rust: `crates/domain/geodesy/src/projection`
([#499](https://github.com/IGNF/isard/issues/499)), on any ellipsoid. The engine places its flat views with it, the
command line reprojects files with it, and the SDK's built-in CRSs are a thin facade over it:
`generated/geodesy/geodesy.ts`, generated from `bindings/geodesy`, calls the crate's WebAssembly module
(`geodesy/module.ts`, `bindings/geodesy/src/crs.rs`), only the CRSs an application plugs (proj4) computed elsewhere. One
file of reference points made with PROJ checks them, `tests/fixtures/crs.json`
([#497](https://github.com/IGNF/isard/issues/497)): read by `cargo test` and by `bun test` (the facade, `gridNorth`),
made again by `isard proj-check`. How to change them: [changing the geodesy](./geodesy).

**Why one implementation, at the cost of a module.** Written twice, in Rust and in TypeScript, the projections had drifted
apart unseen (the panoramas' convergence was 0.3 % short in the page, its metric spherical): isard is to be kept up for
years by many people, a geodesy team among them, who should find one source of truth and not need to know the page or the
engine. The TypeScript formulas took 2.5 KB gzipped; the module takes more (its size and its budget:
`isard_geodesy` in `scripts/build/modules.ts`).

**How it stays synchronous and fast.**

- Its bytes are embedded in the package (`generated/wasm/isard_geodesy_wasm.js`, made by the build) and compiled the
  first time a CRS needs them (`new WebAssembly.Module`, a fraction of a millisecond): a map without one never pays for
  it, and there is no URL to resolve, no `await` before `getCrs`, `reproject` or `gridNorth`, nothing for a bundler to
  configure. No worker loads it: the page alone names CRSs, the vector tiles of another grid made by a module of their
  own (`bindings/regrid`).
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

The meridians' convergence is computed by the crate (`convergence_and_scale`: θ on a cone; on a transverse plane, the
derivative of Krüger's series, taken numerically): the flat views turn by it, the SDK's `gridNorth` returns it for a built-in CRS
(a step of the grid either side, on the ellipsoid, for one plugged), the command line turns panoramas by it.

### The geoid's coverage

`crates/domain/geodesy/src/geoid.rs` holds the IGN's grids of metropolitan France, Corsica and the overseas territories,
described by a manifest (`crates/domain/geodesy/data/geoid/grids.json`), so that a grid is added or replaced without
code ([changing the geodesy](./geodesy#adding-or-replacing-a-geoid-grid)); 0 where there is none. The IGN's relief gives
altitudes, 3D Tiles and GPS ellipsoidal heights: the geoid's height (some 45 to 50 m in mainland France, −40 m in the
Antilles) puts both on one surface, in the map (`geoid::height`) and before it (`isard heights`). The grids, where each
applies and its accuracy: [the French geoid](../guide/basemaps#the-french-geoid).
