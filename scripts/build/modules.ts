/**
 * The WebAssembly modules the package ships: one row each, the only place that lists them. To add one, copy a row
 * (`bindings/README.md`, "Adding a module").
 *
 * Who reads it: `build.ts` (what to compile), `size.ts` (the budgets), `sbom.ts` (the crates shipped),
 * `scripts/docs/example-calls.ts` (what runs in the workers) and `scripts/lint/wasm-modules.ts`, which writes from it
 * the files' URLs in `packages/typescript/src/engine-loader.ts` and the table of `docs/architecture.md`.
 */

export interface WasmModule {
  /** Its file's name, `<name>_bg.wasm`: a URL applications serve and cache, kept when its crate is renamed */
  name: string;
  /** Its crate's folder in `bindings/`; the crate is `isard-bindings-<folder>` */
  folder: string;
  /** Who loads it. `embedded`: its bytes in base64 in a module of the package, compiled by the page, no file to fetch */
  loads: 'page' | 'worker' | 'page or worker' | 'embedded';
  /** What makes it load, after "on the page," or "embedded in the package,": "with the first map" */
  when: string;
  /** What it does, for the docs' table */
  what: string;
  /** Its size measured, gzipped (an embedded one's with its bindings); its budget is 5 % above (`size.ts`) */
  kilobytes: number;
  /** More options of wasm-bindgen */
  bindgen?: string[];
}

/**
 * `__wbg_reset_state`: a module's instance made again with a fresh memory after a trap
 * (`decoding/vector-tiles-module.ts`, `cartography/module-beside.ts`). wasm-bindgen's own way to start a module again
 * after a panic or a trap, the one Cloudflare's Rust Workers use in production:
 * https://blog.cloudflare.com/making-rust-workers-reliable and
 * https://developers.cloudflare.com/changelog/post/2025-09-19-workers-rs-panic-recovery/. The flag was added by
 * https://github.com/wasm-bindgen/wasm-bindgen/pull/4644 and allowed for `--target web` by
 * https://github.com/wasm-bindgen/wasm-bindgen/pull/4909. "Experimental" means it may change between versions, hence
 * wasm-bindgen pinned (Cargo.toml): read its documentation again when raising it
 */
const RESET_STATE = ['--experimental-reset-state-function'];

/** The modules, built in this order */
export const MODULES: WasmModule[] = [
  {
    name: 'isard_webgpu',
    folder: 'engine',
    loads: 'page',
    when: 'with the first map',
    what: 'the engine through WebGPU, 3D Tiles included',
    // The features' styles, colors and expressions for the features the page lists are here rather than in the
    // features module, which every page's script holds
    kilobytes: 1361.9,
  },
  {
    name: 'isard_points',
    folder: 'points',
    loads: 'worker',
    when: 'with the first point cloud',
    what: "its downloads (range requests), the LAZ decoder (COPC, EPT), Potree's DEFAULT nodes",
    kilobytes: 84,
  },
  {
    name: 'isard_potree',
    folder: 'potree',
    loads: 'worker',
    when: 'with the first BROTLI node of a Potree 2.0 cloud',
    what: 'the point cloud module with Brotli, whose dictionary would weigh on every point cloud',
    kilobytes: 176.4,
  },
  {
    name: 'isard_tiles3d',
    folder: 'tiles3d',
    loads: 'worker',
    when: 'with the first tile of a 3D Tiles layer or the first glTF model',
    what: "its content's task run in one call (downloaded, decoded: b3dm, i3dm, cmpt, glb, pnts, meshopt, SPZ; its images decoded and compressed), the engine then only uploading it; a file with Draco, KTX2 or SOG handed to the module with that decoder",
    kilobytes: 155.7,
  },
  {
    name: 'isard_sog',
    folder: 'sog',
    loads: 'worker',
    when: 'with the first SOG file of splats (`addSplats`)',
    what: 'the 3D Tiles module with a lossless WebP decoder',
    kilobytes: 228.1,
  },
  {
    name: 'isard_draco',
    folder: 'draco',
    loads: 'worker',
    when: 'with the first file the 3D Tiles module hands over with Draco requests',
    what: "the decoder alone (`draco-core`), the 3D Tiles module running the task again with the geometry; the native engine's decoder too",
    // The decoder alone: with the 3D Tiles module carried here a second time, the first image of a Draco page came
    // 0.26 s later on Fast 4G
    kilobytes: 107.1,
  },
  {
    name: 'isard_ktx2',
    folder: 'ktx2',
    loads: 'worker',
    when: 'with the first file the 3D Tiles module hands over for its KTX2 images',
    what: "the 3D Tiles module with `basisu` (Basis Universal's transcoder ported); the native engine's too",
    kilobytes: 460.9,
  },
  {
    name: 'isard_collada',
    folder: 'collada',
    loads: 'worker',
    when: "with the first COLLADA model (`addModels({ format: 'collada' })`)",
    what: "its textures downloaded, the document read by `quick-xml` and `isard-graphic-engine::formats::collada` (the native engine's task too), its images decoded",
    // earcut for the concave polygons
    kilobytes: 104.7,
  },
  {
    name: 'isard_ifc',
    folder: 'ifc',
    loads: 'worker',
    when: "with the first IFC model (`addModels({ format: 'ifc' })`)",
    what: "the file's text read, its storeys and elements, their properties (`isard_layers::city::ifc`), beside web-ifc (1.6 MB), fetched with it, which meshes the shapes",
    // The STEP reader, the product classes' table, isard-geodesy's projections for the map conversion, serde_json for
    // the summary
    kilobytes: 100.6,
  },
  {
    name: 'isard_vector_tiles',
    folder: 'vector-tiles',
    loads: 'worker',
    when: 'with the first vector tile',
    what: "the tiles downloaded (`isard_layers::xyz::download`, HTTP, through `isard-system`'s `Fetch` port), read (`isard_layers::mvt`, the one MVT reader), and those of `vectors()` prepared for the engine in one call (`isard_layers::vector_tiles::prepare`: their features styled by the MapLibre style, cut to the tile, their fills triangulated and their lines in pieces), the main thread only uploading them; a basemap's labels made there too (`isard_layers::labels`: texts shaped, icons laid out, glyph ranges fetched); the trees, lamps and street furniture of a tile placed (`isard_layers::city::placed`)",
    kilobytes: 279.8,
    bindgen: RESET_STATE,
  },
  {
    name: 'isard_archives',
    folder: 'archives',
    loads: 'page or worker',
    when: 'with the first `pmtiles://`, `mbtiles://`, `gpkg://` or `cog://` file',
    what: "its tiles read in place by range requests and decompressed, a COG's images and values too (`isard_layers::xyz::cog`; `isard_layers::xyz::archive`: PMTiles directories, MBTiles and GeoPackages, their features too, on `graphic-engine`'s SQLite reader), out of the vector tiles module so that a vector map never loads them; the layer of an archive described from its header and its basic style too",
    // A GeoPackage's elevations with the `png` crate, which reads their tiles of 16 bits
    kilobytes: 270.8,
    bindgen: RESET_STATE,
  },
  {
    name: 'isard_regrid',
    folder: 'regrid',
    loads: 'worker',
    when: 'with the first tile of a vector source in another grid (`ogcSource` with a `tileMatrixSet`)',
    what: "each Web Mercator tile made from the source's tiles (`isard_layers::vector_tiles::regrid`, the projections `isard-geodesy`'s), out of the vector tiles module so that no other map loads the projections",
    // 49 KB more in the vector tiles module, which every map's workers compile
    kilobytes: 94.6,
    bindgen: RESET_STATE,
  },
  {
    name: 'isard_nitf',
    folder: 'nitf',
    loads: 'page or worker',
    when: 'with the first NITF file (`addNitf`)',
    what: "its images described as raster layers and their tiles made from their blocks (`isard_layers::xyz::nitf` on `graphic-engine`'s `formats::nitf`, the JPEG blocks by `zune-jpeg`), out of the archives module so that a PMTiles or MBTiles file never loads the JPEG decoder",
    // `zune-jpeg` is 44 KB heavier since 0.5.19, 8 % faster
    kilobytes: 155,
    bindgen: RESET_STATE,
  },
  {
    name: 'isard_grid',
    folder: 'fields',
    loads: 'worker',
    when: 'with the first GRIB2 or NetCDF file `map.readGrids` reads, or the first square of `map.addStreetWind`',
    what: "a file's grids read for the page, the potential flow round the buildings",
    // Half of it the tiles' download, a map's own (PMTiles and MBTiles archives included), for the buildings of the
    // street wind; then the standard library's formatting and parsing of numbers (CF dates, the grids' JSON)
    kilobytes: 191.8,
  },
  {
    name: 'isard_coordinate_grids',
    folder: 'coordinate-grids',
    loads: 'page',
    when: 'with the first `addMgrsGrid` or `addCrsGrid`',
    what: "the grids' lines and labels for a view (`isard_layers::coordinate_grids`)",
    // The built-in projections that convert the CRS grids' points, the MGRS zones cut as Norway's and Svalbard's are
    kilobytes: 47.2,
  },
  {
    name: 'isard_report',
    folder: 'report',
    loads: 'page',
    when: 'with the first `map.report()`',
    what: 'the causes of slowness read in what it recorded (`isard_map::report`), out of the engine every page downloads',
    // Most of it serde_json and the standard library's formatting of numbers
    kilobytes: 75,
  },
  {
    name: 'isard_geodesy',
    folder: 'geodesy',
    loads: 'embedded',
    when: 'compiled the first time a CRS needs it',
    what: "the CRSs' projections and their names (`crates/domain/geodesy`, `generated/geodesy/geodesy.ts` generated over it), reading no text; the page alone loads it",
    kilobytes: 41.8,
  },
  {
    name: 'isard_geodesy_texts',
    folder: 'geodesy-texts',
    loads: 'embedded',
    when: 'compiled at the first MGRS, `.prj` or proj4 call',
    what: "UTM and MGRS, a `.prj`'s CRS, a proj4 definition's parameters (`crates/domain/geodesy`)",
    // The coordinates control's text is written here rather than in the map module, which every map compiles
    kilobytes: 62.3,
  },
  {
    name: 'isard_features',
    folder: 'features',
    loads: 'embedded',
    when: 'compiled with the first features a layer is given',
    what: "GeoArrow and the exchange formats read into columns, a style's expressions for them (`crates/technique/data`)",
    // Every page downloads this module in its script (75 KB more, 0.12 s before the first image in 4G): the expressions
    // for the features the page lists are the engine's for that reason
    kilobytes: 225.8,
  },
  {
    name: 'isard_map',
    folder: 'map',
    loads: 'embedded',
    when: 'compiled with the first map',
    what: "the map's clock, the sun, the layers' order, the widgets' logic (`crates/domain/map`, `crates/domain/widgets`)",
    // Without the standard library's reading of numbers and its stable sort, 80.3 KB with them, which every page
    // downloads
    kilobytes: 58.5,
  },
  {
    name: 'isard_imagery',
    folder: 'imagery',
    loads: 'embedded',
    when: "compiled at the first `parseKlv`, `klvCamera` or panoramas' walk",
    what: "a video's KLV metadata read and its cameras (a drone video's packets are read by the engine itself), a calibrated panorama set's files read and turned to true north (the page converts the positions through the geodesy module), the walk from panorama to panorama (`isard_layers::imagery`), apart from the map module so that the first map does not compile them",
    kilobytes: 127.4,
  },
  {
    name: 'isard_panoramax',
    folder: 'panoramax',
    loads: 'embedded',
    when: 'compiled at the first `panoramaxPicture`, `panoramaxSequence`, `panoramaxPhoto` or `panoramaxPanoramas`',
    what: "Panoramax's photos and sequences read from its STAC API through the page's `fetch`, with the page's request rules (`isard_layers::imagery::panoramax`), apart from the imagery module so that a panorama set, a drone video or a photo does not compile the web fetch and these readers; `panoramaxStyle()` is a text the page builds, no module",
    kilobytes: 104.9,
  },
  {
    name: 'isard_defense',
    folder: 'defense',
    loads: 'embedded',
    when: 'compiled at the first tactical graphic or layer of military symbols',
    what: "a military plan's tactical graphics, the images a layer of symbols asked its provider for (`isard_layers::defense`)",
    kilobytes: 104.9,
  },
  {
    name: 'isard_services',
    folder: 'services',
    loads: 'page',
    when: 'with the first service asked, or at idle beside a search box',
    what: 'geocoding, routes, isochrones, altitudes, catalogs (`crates/domain/services`), their requests written and their answers read, the page downloading them',
    // A vector tileset in another grid included (isard-geodesy's built-in projections)
    kilobytes: 174.1,
  },
];

/** The crates of `bindings/` the package does not ship, and why */
export const NOT_SHIPPED: Record<string, string> = {
  'military-symbols': "the SDK's symbols ask milsymbol: a row above once the SDK loads it",
};

/** Whether a module's bytes are in the package's JavaScript, no file to fetch */
export const isEmbedded = ({ loads }: WasmModule): boolean => loads === 'embedded';

/** The file a module is fetched from */
export const fileOf = ({ name }: WasmModule): string => `${name}_bg.wasm`;

/** Its crate, as Cargo names it */
export const crateOf = ({ folder }: WasmModule): string => `isard-bindings-${folder}`;

const WHERE: Record<WasmModule['loads'], string> = {
  page: 'on the page',
  worker: 'in the workers',
  'page or worker': 'on the page or in a worker',
  embedded: 'embedded in the package',
};

/** Where and when a module is loaded, in words */
export const loadedOf = ({ loads, when }: WasmModule): string => `${WHERE[loads]}, ${when}`;
