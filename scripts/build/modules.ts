/**
 * The WebAssembly modules the package ships, listed once: built by `build.ts`, their sizes held by `size.ts`, their
 * crates listed by `sbom.ts`.
 */

/**
 * The WebAssembly modules, built in this order: each a crate compiled for wasm32 with some features, its bindings
 * generated (wasm-bindgen) under its name in `bindings`, then made smaller and faster (wasm-opt). Some crates are built
 * more than once with other features, so each module is bound before the next is compiled (they share Cargo's output
 * file). `bindgen`: more options of wasm-bindgen for that module.
 */
export const MODULES: { name: string; crate: string; cargo: string[]; bindgen?: string[]; why: string }[] = [
  {
    name: 'isard_webgpu',
    crate: 'isard_bindings_engine',
    cargo: ['-p', 'isard-bindings-engine'],
    why: 'the engine through WebGPU',
  },
  {
    name: 'isard_points',
    crate: 'isard_bindings_points',
    cargo: ['-p', 'isard-bindings-points'],
    why: 'the LAZ decoder of COPC chunks, loaded by the decoding workers with the first point cloud',
  },
  {
    name: 'isard_potree',
    crate: 'isard_bindings_potree',
    cargo: ['-p', 'isard-bindings-potree'],
    // Brotli's dictionary would weigh on every point cloud
    why: "the point cloud module with Brotli, for Potree 2.0's BROTLI nodes, loaded with the first of them only",
  },
  {
    name: 'isard_tiles3d',
    crate: 'isard_bindings_tiles3d',
    cargo: ['-p', 'isard-bindings-tiles3d'],
    why: "a 3D tile's content or a glTF model downloaded, decoded and its images prepared for the GPU in one call, in the decoding workers, loaded with the first tile",
  },
  {
    name: 'isard_sog',
    crate: 'isard_bindings_sog',
    cargo: ['-p', 'isard-bindings-sog'],
    // Its WebP decoder left out of the 3D Tiles module
    why: "the 3D Tiles module with SOG splats' WebP images decoded (`addSplats`), loaded with the first SOG file",
  },
  {
    name: 'isard_draco',
    crate: 'isard_bindings_draco',
    cargo: ['-p', 'isard-bindings-draco'],
    why: "Draco geometry decoded (isard-graphic-engine's draco-core, through bindings/draco), in the decoding workers, with the first file the 3D Tiles module hands over with Draco requests",
  },
  {
    name: 'isard_ktx2',
    crate: 'isard_bindings_ktx2',
    cargo: ['-p', 'isard-bindings-ktx2'],
    why: "the 3D Tiles module with KTX2 images transcoded for the GPU (isard-graphic-engine's basisu, through bindings/ktx2), in the decoding workers, with the first file the 3D Tiles module hands over for its KTX2 images",
  },
  {
    name: 'isard_collada',
    crate: 'isard_bindings_collada',
    cargo: ['-p', 'isard-bindings-collada'],
    why: "COLLADA models read (isard-graphic-engine's formats::collada and quick-xml, through bindings/collada), in the decoding workers, with the first COLLADA model",
  },
  {
    name: 'isard_ifc',
    crate: 'isard_bindings_ifc',
    cargo: ['-p', 'isard-bindings-ifc'],
    why: "IFC models' storeys, elements, properties and placement read (isard-layers' city::ifc, through bindings/ifc), their parts meshed by web-ifc put together, in the decoding workers, with the first IFC model",
  },
  {
    name: 'isard_vector_tiles',
    crate: 'isard_bindings_vector_tiles',
    cargo: ['-p', 'isard-bindings-vector-tiles'],
    // `__wbg_reset_state`: its instance made again with a fresh memory after a trap (`decoding/vector-tiles-module.ts`).
    // wasm-bindgen's own way to start a module again after a panic or a trap, the one Cloudflare's Rust Workers use in
    // production: https://blog.cloudflare.com/making-rust-workers-reliable and
    // https://developers.cloudflare.com/changelog/post/2025-09-19-workers-rs-panic-recovery/. The flag was added by
    // https://github.com/wasm-bindgen/wasm-bindgen/pull/4644 and allowed for `--target web` by
    // https://github.com/wasm-bindgen/wasm-bindgen/pull/4909. "Experimental" means it may change between versions,
    // hence wasm-bindgen pinned (Cargo.toml): read its documentation again when raising it
    bindgen: ['--experimental-reset-state-function'],
    why: 'the vector tiles downloaded through the Fetch port (HTTP alone, the files of tiles read by the archives module) and read, and those of `vectors()` styled, cut and made ready for the GPU in one call (isard-layers and isard-system, through bindings/vector-tiles), in the workers, with the first tile',
  },
  {
    name: 'isard_archives',
    crate: 'isard_bindings_archives',
    cargo: ['-p', 'isard-bindings-archives'],
    // Its instance made again with a fresh memory after a trap (`cartography/module-beside.ts`), as the vector tiles module's
    bindgen: ['--experimental-reset-state-function'],
    why: "the tiles of PMTiles archives and MBTiles files read in place (isard-layers' xyz::archive, through bindings/archives), in the page or a worker, with the first of them",
  },
  {
    name: 'isard_regrid',
    crate: 'isard_bindings_regrid',
    cargo: ['-p', 'isard-bindings-regrid'],
    // Its instance made again with a fresh memory after a trap (`cartography/module-beside.ts`), as the archives module's
    bindgen: ['--experimental-reset-state-function'],
    why: "the Web Mercator tiles of a vector source in another grid made from its tiles (isard-layers' vector_tiles::regrid, through bindings/regrid), in a worker, with the first such tile",
  },
  {
    name: 'isard_nitf',
    crate: 'isard_bindings_nitf',
    cargo: ['-p', 'isard-bindings-nitf'],
    // Its instance made again with a fresh memory after a trap (`cartography/module-beside.ts`), as the archives module's
    bindgen: ['--experimental-reset-state-function'],
    why: "the images of a NITF file and their tiles made from its blocks (isard-layers' xyz::nitf, through bindings/nitf), in the page or a worker, with the first NITF file",
  },
  {
    name: 'isard_grid',
    crate: 'isard_bindings_fields',
    cargo: ['-p', 'isard-bindings-fields'],
    why: "GRIB2 and NetCDF files read into grids (a model's wind: isard-layers' fields) and the wind through a city's streets (isard-analysis), through bindings/fields, by the decoding workers, with the first one",
  },
  {
    name: 'isard_coordinate_grids',
    crate: 'isard_bindings_coordinate_grids',
    cargo: ['-p', 'isard-bindings-coordinate-grids'],
    why: 'the MGRS grid and the CRS grids (`addMgrsGrid`, `addCrsGrid`) on crates/domain/layers, through bindings/coordinate-grids, fetched with the first grid',
  },
  {
    name: 'isard_report',
    crate: 'isard_bindings_report',
    cargo: ['-p', 'isard-bindings-report'],
    why: 'the reading of a recording of `GeoMap.report` (isard-map), through bindings/report, fetched with the first report',
  },
  {
    name: 'isard_geodesy',
    crate: 'isard_bindings_geodesy',
    cargo: ['-p', 'isard-bindings-geodesy'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "the SDK's CRSs (`geodesy/geodesy.api.ts`) on crates/domain/geodesy, through bindings/geodesy, compiled at the first CRS's conversion",
  },
  {
    name: 'isard_geodesy_texts',
    crate: 'isard_bindings_geodesy_texts',
    cargo: ['-p', 'isard-bindings-geodesy-texts'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: 'MGRS, the .prj reading and the proj4 definitions of the SDK (`geodesy/geodesy.api.ts`) on crates/domain/geodesy, through bindings/geodesy-texts, compiled at their first call',
  },
  {
    name: 'isard_features',
    crate: 'isard_bindings_features',
    cargo: ['-p', 'isard-bindings-features'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "a GeoArrow table's geometry column read from its buffers (`addFills`, `addLines`, `addCircles` given a table) on crates/technique/data, through bindings/features, compiled with the first table",
  },
  {
    name: 'isard_map',
    crate: 'isard_bindings_map',
    cargo: ['-p', 'isard-bindings-map'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "the map kept across its engines (`MapModel`: the layers' drawing order, the clock, the sun), its series of steps and the sun's position (`map/clock.ts`, `map/module.api.ts`) on crates/domain/map, through bindings/map, compiled with the first map",
  },
  {
    name: 'isard_imagery',
    crate: 'isard_bindings_imagery',
    cargo: ['-p', 'isard-bindings-imagery'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "a drone video's KLV metadata and its cameras, the panoramas' walk (`imagery/module.api.ts`) on crates/domain/layers, through bindings/imagery, compiled at their first call",
  },
  {
    name: 'isard_panoramax',
    crate: 'isard_bindings_panoramax',
    cargo: ['-p', 'isard-bindings-panoramax'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "Panoramax's photos and sequences read from its STAC API through the page's fetch (`imagery/panoramax.api.ts`) on crates/domain/layers, through bindings/panoramax, compiled at the first Panoramax call",
  },
  {
    name: 'isard_defense',
    crate: 'isard_bindings_defense',
    cargo: ['-p', 'isard-bindings-defense'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "a military plan's tactical graphics (`defense/module.api.ts`) on crates/domain/layers, through bindings/defense, compiled at their first call",
  },
  {
    name: 'isard_services',
    crate: 'isard_bindings_services',
    cargo: ['-p', 'isard-bindings-services'],
    why: "the remote services' requests written and their answers read (geocoding, routes, altitudes, catalogs) on crates/domain/services, through bindings/services, fetched by the page with the first service asked or at idle beside a search box",
  },
];

/** The modules embedded in the package, never fetched: not copied next to the bundles */
export const EMBEDDED = new Set([
  'isard_geodesy',
  'isard_geodesy_texts',
  'isard_features',
  'isard_map',
  'isard_imagery',
  'isard_panoramax',
  'isard_defense',
]);
