/**
 * Size budget of what the package ships, run at the end of `bun run build` (so by the checks too): the gzipped size
 * of the engines, of the package's modules, of the engines' bindings and of the workers, printed, and the build failed
 * if one is over its budget. `bun scripts/build/size.ts` checks the last build again.
 *
 * The budgets are about 5 % above the sizes measured when they were set: a growth is a decision, not an accident. To
 * raise one deliberately, set it to the new gzipped size printed by the build plus about 5 %, in the commit that makes
 * the code bigger, and correct its reason (the size measured, what it is made of, why it is there): what it was before
 * is git's to say (`git log -L '/isard_map:/,+1:scripts/build/size.ts'`). Update the sizes
 * quoted in the README and the architecture page if they change (`bun run lint` fails past 10 %: `scripts/lint/doc-sizes.ts`).
 *
 *   bun scripts/build/size.ts        the last build checked again
 *
 * Reading the output: a line per budget, its raw size, its gzipped size, the budget and how much of it is used; the
 * package's modules then folder by folder (no budget of their own: where a growth is). `OVER BUDGET` marks a size
 * past its budget, and the build fails naming it.
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { EMBEDDED, MODULES } from './modules.ts';

/**
 * Budgets: gzipped KB (1024 bytes, gzip level 9). Above each, what the file is, then its reason: the size measured when
 * the budget was last set, and what weighs in it.
 */
export const BUDGETS = {
  /** The engine through WebGPU, which maps load where the browser has it (3D Tiles included) */
  // 1361.9 KB measured, with the features' styles, colors and expressions for the features the page lists: here
  // rather than in the features module, which every page's script holds
  'isard_webgpu_bg.wasm': 1430,
  /** The point cloud module (the LAZ decoder of COPC), loaded by the decoding workers with the first point cloud */
  // 84.0 KB measured: it downloads its nodes itself (the Fetch port, wasm-bindgen's promises)
  'isard_points_bg.wasm': 88,
  /** The Potree module (the point cloud module with Brotli and its dictionary: Potree 2.0's BROTLI nodes), loaded by the
   * decoding workers with the first BROTLI node only */
  // 176.4 KB measured: the point cloud module, and Brotli's dictionary
  'isard_potree_bg.wasm': 185.2,
  /** The 3D Tiles module (a tile's content decoded for the GPU: b3dm, i3dm, cmpt, glb, pnts, meshopt), loaded by the decoding
   * workers with the first tile */
  // 155.7 KB measured: it downloads the contents itself, inflates the SPZ streams (flate2) and reads the models' glTF
  'isard_tiles3d_bg.wasm': 163.5,
  /** The SOG module (the 3D Tiles module with SOG splats' lossless WebP decoded: `addSplats`), loaded by the decoding
   * workers with the first SOG file only */
  // 228.1 KB measured: the 3D Tiles module, and the WebP decoder
  'isard_sog_bg.wasm': 239.5,
  /** The Draco module (bindings/draco: Draco geometry decoded by draco-core, the decoder alone), loaded by the decoding
   * workers with the first file the 3D Tiles module hands over with Draco requests, in place of Google's decoder
   * (gstatic.com) */
  // 107.1 KB measured. The decoder alone: with the 3D Tiles module carried here a second time, the first image of a
  // Draco page came 0.26 s later on Fast 4G
  'isard_draco_bg.wasm': 112.5,
  /** The KTX2 module (bindings/ktx2: the 3D Tiles module with KTX2 images transcoded by basisu),
   * loaded by the decoding workers with the first file the 3D Tiles module hands over for its KTX2 images, in place of
   * three.js's Basis transcoder (jsDelivr) */
  // 460.9 KB measured: the 3D Tiles module, and basisu
  'isard_ktx2_bg.wasm': 484,
  /** The COLLADA module (bindings/collada: COLLADA models read by quick-xml and isard-graphic-engine), loaded by the
   * decoding workers with the first COLLADA model */
  // 104.7 KB measured: it downloads the model and its textures itself, the browser decoding the images; earcut for the
  // concave polygons
  'isard_collada_bg.wasm': 109.9,
  /** The IFC module (bindings/ifc: an IFC file's STEP text read by isard-layers' city::ifc, its parts put together),
   * loaded by the decoding workers with the first IFC model; web-ifc, which meshes it, is fetched beside it */
  // 100.6 KB measured: the STEP reader, the product classes' table, isard-geodesy's projections for the map
  // conversion, serde_json for the summary; beside web-ifc's 1.6 MB
  'isard_ifc_bg.wasm': 105.6,
  /** The vector tiles module (bindings/vector-tiles: the vector tiles read, those of `vectors()` styled, cut to the tile
   * and made ready for the GPU), loaded by the workers with the first tile */
  // 279.8 KB measured: its tasks download their source tile themselves and keep it; the polygons' label points, the
  // labels' sort keys and letter spacing
  'isard_vector_tiles_bg.wasm': 293.8,
  /** The archives module (bindings/archives: the tiles of PMTiles archives, MBTiles files and GeoPackages read in
   * place by `isard-layers::xyz::archive`, a COG's head and tiles by `xyz::cog`), loaded by the page or a task
   * worker with the first of them */
  // 270.8 KB measured, a GeoPackage's contents, CRSs, features and elevations included (these with the `png` crate,
  // which reads their tiles of 16 bits)
  'isard_archives_bg.wasm': 284.3,
  /** The NITF module (bindings/nitf: the images of a NITF file as raster layers and their tiles made from its blocks
   * by `isard-layers::xyz::nitf`), loaded by the page or a worker with the first NITF file */
  // 155.0 KB measured (`zune-jpeg` for the JPEG blocks, 44 KB heavier since 0.5.19, 8 % faster): out of the archives
  // module, so that a PMTiles or MBTiles file never downloads the JPEG decoder
  'isard_nitf_bg.wasm': 162.8,
  /** The regrid module (bindings/regrid: a Web Mercator vector tile made from the tiles of a source in another grid by
   * `isard-layers::vector_tiles::regrid`), loaded by a worker with the first such tile */
  // 94.6 KB measured: out of the vector tiles module, which every map's workers compile (49 KB more there), so that
  // only a map with such a source pays for it
  'isard_regrid_bg.wasm': 99.3,
  /** The grid module (GRIB2 and NetCDF files read into grids, `map.readGrids`), loaded by the workers with the
   * first file: most of it the standard library's formatting and parsing of numbers (CF dates, the grids' JSON) */
  // 101.5 KB measured, the wind among a city's streets included (a style loaded, its vector tiles read)
  'isard_grid_bg.wasm': 106.6,
  /** The coordinate grids module (bindings/coordinate-grids on `isard_layers::coordinate_grids`: the MGRS grid's and a
   * CRS grid's lines and labels, `addMgrsGrid`, `addCrsGrid`), fetched by the page with the first grid */
  // 47.2 KB measured: the built-in projections that convert the CRS grids' points, the MGRS zones cut as Norway's and
  // Svalbard's are
  'isard_coordinate_grids_bg.wasm': 49.6,
  /** The report module (bindings/report on `isard_map::report`: the reading of what `GeoMap.report` recorded), fetched
   * by the page with the first report: 75.0 KB measured, most of it serde_json and the standard library's formatting of
   * numbers; in the engine every page downloaded it */
  'isard_report_bg.wasm': 78.8,
  /** The services module (bindings/services on crates/domain/services: the requests of geocoding, routes, isochrones,
   * altitudes, WMTS capabilities, OGC API collections and tilesets written, their answers read, the tile matrix sets of
   * WMTS layers and OGC tilesets), fetched by the page with the first service asked, or at idle beside a search box */
  // 174.1 KB measured, a vector tileset in another grid included (isard-geodesy's built-in projections)
  'isard_services_bg.wasm': 182.8,
  /** The geodesy module (bindings/geodesy on crates/domain/geodesy: the CRSs' projections and their names,
   * `generated/geodesy/geodesy.ts` on it), embedded in base64 in a module of the package and compiled at its first CRS,
   * with its bindings */
  // 41.8 KB measured
  isard_geodesy: 43.9,
  /** The geodesy texts module (bindings/geodesy-texts on crates/domain/geodesy: MGRS written and read, a .prj's CRS,
   * a proj4 definition's parameters), embedded in base64 in a module of the package and compiled at the first MGRS,
   * .prj or proj4 call, with its bindings */
  // 62.3 KB measured: the coordinates control's text is written here rather than in the map module, which every map
  // compiles
  isard_geodesy_texts: 65.4,
  /** The features module (bindings/features on crates/technique/data: a GeoArrow table's geometry column read from its
   * buffers, WKB included), embedded in base64 in a module of the package and compiled with the first table a feature
   * layer is given, with its bindings */
  // 225.8 KB measured. Every page downloads this module in its script (75 KB more, 0.12 s before the first image in
  // 4G): the expressions for the features the page lists are the engine's for that reason
  isard_features: 237.1,
  /** The map module (bindings/map on crates/domain/map: the layers' drawing order, the map's clock, its series of
   * steps, the sun's position), embedded in base64 in a module of the package and compiled with the first map, with
   * its bindings */
  // 58.5 KB measured. Without the standard library's reading of numbers and its stable sort, 80.3 KB with them, which
  // every page downloads
  isard_map: 61.4,
  /** The imagery module (bindings/imagery on crates/domain/layers' imagery: a drone video's KLV metadata read and its
   * cameras, the panoramas' walk), embedded in base64 in a module of the package and compiled at its first call, with
   * its bindings */
  // 127.4 KB measured; Panoramax in a module of its own (below), so that a panorama set, a drone video or a photo
  // does not compile it
  isard_imagery: 133.8,
  /** The Panoramax module (bindings/panoramax on crates/domain/layers' imagery::panoramax: its photos and sequences
   * read from its STAC API through the page's `fetch`), embedded in base64 in a module of the package and compiled at
   * the first Panoramax call, with its bindings */
  // 97.3 KB measured, paid at the first Panoramax read or photo only; `panoramaxStyle()` asks for no module
  isard_panoramax: 102.2,
  /** The defense module (bindings/defense on crates/domain/layers' defense: a military plan's tactical graphics),
   * embedded in base64 in a module of the package and compiled at its first call, with its bindings */
  // The tactical graphics, and the images a layer of military symbols asks its provider for
  isard_defense: 102.2,
  /** The package's modules (every .js under dist, its folders included, but the workers and the bindings in
   * dist/generated/wasm, budgets of their own), all together; each gzipped on its own here, smaller minified in an
   * application's bundle, and many in it only when imported */
  // 292.5 KB measured
  modules: 307,
  /** The engine's JavaScript bindings through WebGPU and the point cloud module's (wasm-bindgen), their doc comments
   * included: wasm-bindgen copies them as JSDoc */
  // 55.5 KB measured
  bindings: 58.3,
  /** The other modules' bindings in dist/generated/wasm (wasm-bindgen): the grid module's, and those the workers bundle
   * a copy of (3D Tiles, SOG, Potree, vector tiles, Draco, KTX2) */
  // 79.0 KB measured
  'other bindings': 83,
  /** The decoding worker (3D Tiles, glTF, COPC), with the bindings of the modules it runs */
  // 25.0 KB measured: the bindings of the vector tiles, archives, NITF and regrid modules, besides 3D Tiles and the
  // point clouds
  'decoder.worker.js': 26.3,
  /** The decoding jobs as a file for a page without decoding workers (`workers: false`), loaded by URL when its first
   * job is asked for; the same code as `decoder.worker.js`, plus the module that hands the jobs to the page */
  // 24.7 KB measured
  'decoder.page.js': 25.9,
} as const;

const root = join(import.meta.dir, '../..');
const dist = join(root, 'packages/typescript/dist');

/** Each file's raw and gzipped size, read and compressed once: the modules are measured in all and by folder */
const sizes = new Map<string, { raw: number; gzip: number }>();

const sizeOf = (file: string) => {
  const known = sizes.get(file);

  if (known) return known;

  const bytes = readFileSync(join(dist, file));
  const size = { raw: bytes.length, gzip: Bun.gzipSync(bytes, { level: 9 }).length };

  sizes.set(file, size);

  return size;
};

const measure = (files: string[]): { raw: number; gzip: number } =>
  files.map(sizeOf).reduce((a, b) => ({ raw: a.raw + b.raw, gzip: a.gzip + b.gzip }), { raw: 0, gzip: 0 });

const kb = (bytes: number) => `${(bytes / 1024).toFixed(1)} KB`;

/** Prints the modules' gzipped size folder by folder (`.` the top level, `generated` all the generated ones), so that a
 * growth shows where it is */
const printFolders = (modules: string[]) => {
  const folderOf = (file: string) => (file.includes('/') ? file.slice(0, file.indexOf('/')) : '.');
  const folders = [...new Set(modules.map(folderOf))].sort();

  folders.forEach((folder) => {
    const files = modules.filter((file) => folderOf(file) === folder);
    const { raw, gzip } = measure(files);

    console.log(
      `    ${`${folder} (${files.length})`.padEnd(20)} ${kb(raw).padStart(10)} raw ${kb(gzip).padStart(10)} gzip`,
    );
  });
};

/** The modules whose bindings have a budget of their own: the engine's, and the first point cloud's */
const FIRST_BINDINGS = ['isard_webgpu', 'isard_points'];

/** Prints the sizes against their budgets; false if one is over, or if a file shipped has none */
export const checkSizes = (): boolean => {
  const modules = [...new Bun.Glob('**/*.js').scanSync(dist)]
    .filter((file) => !file.endsWith('.worker.js') && file !== 'decoder.page.js' && !file.startsWith('generated/wasm/'))
    .sort();
  const beside = MODULES.filter(({ name }) => !EMBEDDED.has(name)).map(({ name }) => name);
  const groups: Record<string, string[]> = {
    ...Object.fromEntries(beside.map((name) => [`${name}_bg.wasm`, [`${name}_bg.wasm`]])),
    ...Object.fromEntries(
      [...EMBEDDED].map((name) => [name, [`generated/wasm/${name}_wasm.js`, `generated/wasm/${name}.js`]]),
    ),
    modules,
    bindings: FIRST_BINDINGS.map((name) => `generated/wasm/${name}.js`),
    'other bindings': beside
      .filter((name) => !FIRST_BINDINGS.includes(name))
      .map((name) => `generated/wasm/${name}.js`),
    'decoder.worker.js': ['decoder.worker.js'],
    'decoder.page.js': ['decoder.page.js'],
  };
  const grouped = new Set(Object.values(groups).flat());
  // A file no budget counts would grow unseen
  const uncounted = [
    ...[...new Bun.Glob('**/*.{js,wasm}').scanSync(dist)].filter((file) => !grouped.has(file)),
    ...Object.keys(groups).filter((name) => !(name in BUDGETS)),
  ];

  if (uncounted.length) {
    console.error(`Without a budget in scripts/build/size.ts: ${uncounted.join(', ')}`);

    return false;
  }

  console.log('size (gzipped, against its budget: how much of it is used)');

  const overs = (Object.entries(groups) as [keyof typeof BUDGETS, string[]][]).flatMap(([name, files]) => {
    const { raw, gzip } = measure(files);
    const budget = BUDGETS[name] * 1024;
    const over = gzip > budget;
    const label = name === 'modules' ? `${files.length} modules` : name;
    const used = `${((gzip / budget) * 100).toFixed(1)} %`;

    console.log(
      `  ${label.padEnd(22)} ${kb(raw).padStart(10)} raw ${kb(gzip).padStart(10)} gzip / ${kb(budget).padStart(10)} ${used.padStart(7)}${over ? '  OVER BUDGET' : ''}`,
    );

    if (name === 'modules') printFolders(files);

    return over ? [name] : [];
  });

  if (overs.length) {
    console.error(
      `Over budget: ${overs.join(', ')}. To raise a budget deliberately, see the head of scripts/build/size.ts`,
    );
  }

  return overs.length === 0;
};

if (import.meta.main && !checkSizes()) process.exit(1);
