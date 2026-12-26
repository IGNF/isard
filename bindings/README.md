# The WebAssembly modules' bindings

`isard-bindings`: the entry points through which the SDK loads the target's crates in the browser. Each crate here
builds one WebAssembly file, loaded on its own (`scripts/build/build.ts` builds it, `scripts/build/size.ts` holds its
size budget).

| Crate | Folder | Its file | What it exposes |
|---|---|---|---|
| `isard-bindings-geodesy` | [`geodesy/`](geodesy/) | `isard_geodesy_bg.wasm`, embedded in the package | the SDK's built-in CRSs (`packages/typescript/src/geodesy/module.ts`) on `isard-geodesy`'s projections |
| `isard-bindings-services` | [`services/`](services/) | `isard_services_bg.wasm`, fetched by the page with the first service asked, or at idle beside a search box | the SDK's remote services on `isard-services`: their requests written (`…Urls`) and their answers read (`read…`, numbers in a `Float64Array` and texts joined in a string), the page downloading them between the two with its own `fetch`: geocoding, reverse geocoding, routes, isochrones, altitudes, WMTS capabilities, OGC API collections; their SDK functions generated from the declarations here (`services/services.api.ts`) |
| `isard-bindings-archives` | [`archives/`](archives/) | `isard_archives_bg.wasm`, loaded by the page or a worker with the first `pmtiles://`, `mbtiles://`, `gpkg://` or `cog://` file | the tiles of PMTiles archives, MBTiles files and GeoPackage tile tables read in place by range requests through the `Fetch` port of `isard-system::web` and decompressed (`readArchiveTile`, `describeArchive`, `geoPackageTiles`: `isard-layers::xyz::archive`), a Cloud-Optimized GeoTIFF's grid, images and values (`describeCog`, `readCogTile`, `readCogValues`, `cogValueRange`: `isard-layers::xyz::cog`; the page's request rules: `setRequestHeaders`, `setUrlCheck`) |
| `isard-bindings-nitf` | [`nitf/`](nitf/) | `isard_nitf_bg.wasm`, loaded by the page or a worker with the first NITF file | the images of a NITF file as raster layers and their tiles (`nitf://`) made from its blocks, JPEG ones included, the file read whole through the `Fetch` port of `isard-system::web` (`nitfLayers`, `readNitfTile`: `isard-layers::xyz::nitf`; the page's request rules: `setRequestHeaders`, `setUrlCheck`) |
| `isard-bindings-regrid` | [`regrid/`](regrid/) | `isard_regrid_bg.wasm`, loaded by a worker with the first tile of a vector source in another grid | a Web Mercator vector tile made from the tiles of a source in another grid (`regriddedTile`, `isard-layers::vector_tiles::regrid`), the source tiles read by the worker |
| `isard-bindings-vector-tiles` | [`vector-tiles/`](vector-tiles/) | `isard_vector_tiles_bg.wasm`, loaded by the workers with their first tile | the vector tiles downloaded through the `Fetch` port of `isard-system::web` (`downloadTile`, HTTP, its bytes, aborted by the worker's `AbortSignal`; the page's request rules: `setRequestHeaders`, `setUrlCheck`), read (`readVectorTile`, for the workers' jobs not ported yet), the tasks of `vectors()` run under the style the engine broadcast (`VectorTileTaskStyle`), each tile prepared for the engine in one call (`runVectorTileTask`: `isard-layers::vector_tiles::task::run`), or its styles alone when the task restyles it |
| `isard-bindings-geodesy-texts` | [`geodesy-texts/`](geodesy-texts/) | `isard_geodesy_texts_bg.wasm`, embedded in the package, compiled at its first call | UTM and MGRS and a `.prj`'s CRS (declared for `bun run api`, which writes `geodesy/geodesy.api.ts`), apart so that a CRS's first conversion compiles the projections alone |
| `isard-bindings-features` | [`features/`](features/) | `isard_features_bg.wasm`, embedded in the package, compiled with the first GeoArrow table or file a feature layer is given | a GeoArrow table's geometry column read from the buffers the SDK lists (`geoArrowColumn`, then `interleavedChunk`, `separatedChunk` or `wkbChunk`, then `read` in a kind: `isard-data::features::formats::geoarrow`), its positions in the column's CRS (`packages/typescript/src/data/geoarrow.ts`) |
| `isard-bindings-map` | [`map/`](map/) | `isard_map_bg.wasm`, embedded in the package, compiled with the first map | the map's time on `isard-map::time`: its clock (`Clock`, a class the page's frames drive, `map/clock.ts`), a series of steps (`stepAtOrBefore`, `stepsAround`), the sun's position and the night under it (`sunPosition`, `sunNight`, declared for `bun run api`, which writes `map/module.api.ts`); a style's small values: CSS colors, zoom stops, sprites' URLs (`map/src/style.rs`) |
| `isard-bindings-imagery` | [`imagery/`](imagery/) | `isard_imagery_bg.wasm`, embedded in the package, compiled at its first call | a drone video's KLV metadata read and its cameras (`parseKlv`, `klvCamera`, `klvCameraAt`: `isard-layers::imagery::klv`, crossing as JSON) and the panoramas' walk (`isard-layers::imagery::panoramas`), declared for `bun run api`, which writes `imagery/module.api.ts`; apart from the map module so that the first map does not compile the KLV reader and serde_json |
| `isard-bindings-defense` | [`defense/`](defense/) | `isard_defense_bg.wasm`, embedded in the package, compiled at its first call | a military plan's tactical graphics (`tacticalGraphic`, `tacticalKind`, `mergeTactical`: `isard-layers::defense::tactical`, crossing as JSON), declared for `bun run api`, which writes `defense/module.api.ts`, and the images a layer of military symbols asked its provider for (`MilitarySymbolImages` on `defense::symbol_images`, read by `defense/symbols.ts`); apart so that a page without a plan compiles none of it |
| `isard-bindings-military-symbols` | [`military-symbols/`](military-symbols/) | `isard_military_symbols_bg.wasm`, a file of its own, to be loaded with the first military symbol (nothing loads it yet: the SDK's symbols still ask milsymbol) | a symbol of MIL-STD-2525 or APP-6 drawn as an image from its code (`symbolImage`: `isard-layers::defense::symbols`, its tables written from milsymbol and `tiny-skia`) |
| `isard-bindings-panoramax` | [`panoramax/`](panoramax/) | `isard_panoramax_bg.wasm`, embedded in the package, compiled at the first Panoramax call | Panoramax's photos and sequences read from its STAC API through the `Fetch` port of `isard-system::web` with the page's request rules (`panoramaxPicture`, `panoramaxSequence`, async) and a photo as `addPhoto` or `addPanoramas` take it (`panoramaxPhoto`, `panoramaxPanoramas`), `isard-layers::imagery::panoramax`, declared for `bun run api`, which writes `imagery/panoramax.api.ts`; apart from the imagery module so that a panorama set, a drone video or a photo does not compile the web fetch, its promises and these readers |
| `isard-bindings-coordinate-grids` | [`coordinate-grids/`](coordinate-grids/) | `isard_coordinate_grids_bg.wasm`, fetched by the page with the first grid | the MGRS grid's and a projected CRS's lines and labels for a view (`isard-layers::coordinate_grids`; `packages/typescript/src/cartography/coordinate-grids.ts`), so that a page converting coordinates does not load them |
| `isard-bindings-draco` | [`draco/`](draco/) | `isard_draco_bg.wasm`, loaded by the decoding workers with the first file the 3D Tiles module hands over with Draco requests | Draco geometry decoded (`isard-graphic-engine::formats::draco`, draco-core), the decoder alone as Cesium's `decodeDraco.js` and three.js's `DRACOLoader`: `decodeDraco`, the geometry of a request the 3D Tiles module hands over, then given back to its `runTiles3dTask` or `runModelTask` |
| `isard-bindings-points` | [`points/`](points/) | `isard_points_bg.wasm`, loaded by the decoding workers with the first point cloud | a point cloud's node decoded into the GPU's vertices (`isard-layers::lidar::points`: a COPC chunk, an EPT or Potree 1.x node's LAS or LAZ file, a Potree 2.0 node), the files of a tile of LiDAR HD's index (`isard-layers::lidar::files::lidar_hd`) |
| `isard-bindings-potree` | [`potree/`](potree/) | `isard_potree_bg.wasm`, loaded by the decoding workers with the first Potree 2.0 `BROTLI` node | the point cloud module's exports built with Brotli (`isard-layers`' feature `brotli`), so that the point cloud module does not carry Brotli and its dictionary |
| `isard-bindings-collada` | [`collada/`](collada/) | `isard_collada_bg.wasm`, loaded by the decoding workers with the first COLLADA model | `colladaImages`, `decodeCollada`: a COLLADA document's textures' paths, then the document read with their bytes (`isard-graphic-engine::formats::collada`, quick-xml) into the 3D Tiles module's `EncodedTile`, so that the 3D Tiles module does not carry the XML reader |
| `isard-bindings-ktx2` | [`ktx2/`](ktx2/) | `isard_ktx2_bg.wasm`, loaded by the decoding workers with the first file the 3D Tiles module hands over for its KTX2 images | the 3D Tiles module (`bindings/tiles3d`) built with KTX2 images (Basis Universal) transcoded into the best format the page's GPU reads (`isard-graphic-engine::formats::ktx2`, basisu) and Draco geometry decoded |

## What goes here

- The JavaScript boundary of a crate of `crates/`: the `#[wasm_bindgen]` functions and types, their names as the SDK
  calls them (`js_name`), the conversion of their arguments and results (an array of points converted in place, a
  result left in the module's memory).
- One crate per WebAssembly file. Two files loaded at different times (one with the first point cloud, another with the
  first 3D tile) are two crates, so that a page pays only for what it uses.
- Its features, when a crate of `crates/` has one that only matters to this module (the geodesy module turns on
  `isard-geodesy`'s `libm-sincos`).

## What does not go here

- A computation. A projection, a decoder, a traversal is written in its crate of `crates/` and tested there, natively;
  the binding only calls it. A function that does more than convert its arguments, call the crate and convert the
  result is in the wrong place.
- A dependency on `legacy/`: a binding wraps the target's crates only (`scripts/lint/dependency-rule.ts`).
- `wasm-bindgen` in a crate of `crates/`: the target's crates stay pure libraries, without a `module` feature or a
  `cdylib` crate type. The one exception is `isard-system`'s `web` feature, the browser's side of the ports, which a
  binding turns on.

The former base's modules (`legacy/crates/*`, their `module` feature) keep their own bindings until their notion is
ported to `crates/`; its binding then moves here.

The rules for a crate's folder are those of every crate: Cargo's layout (`scripts/lint/crate-layout.ts`) and the unit
tests inline (`scripts/lint/inline-tests.ts`).
