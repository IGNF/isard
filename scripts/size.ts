/**
 * Size budget of what the package ships, run at the end of `bun run build` (so by the checks too): the gzipped size
 * of the engines, of the package's modules, of the engines' bindings and of the workers, printed, and the build failed
 * if one is over its budget. `bun scripts/size.ts` checks the last build again.
 *
 * The budgets are about 5 % above the sizes measured when they were set: a growth is a decision, not an accident. To
 * raise one deliberately, set it to the new gzipped size printed by the build plus about 5 %, in the commit that makes
 * the code bigger, and add a line to its history (the budget raised from, what grew, by how much); update the sizes
 * quoted in the README and the guide if they change.
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

/**
 * Budgets: gzipped KB (1024 bytes, gzip level 9), set on 2026-10-17 (the point clouds and PMTiles on 2026-10-19). Under
 * each, its history: the budget it was raised from, what made the code grow, and by how much.
 */
const BUDGETS = {
  /** The engine maps load first, without 3D Tiles */
  // 225  icons of the symbol layers (their atlas, their quads, a text placed with its icon)       +1.9
  // 228  custom layers (the page's WebGL within the frame, its matrices, the state set back)      +1.9
  // 230  viewshed (its depth cube, the screen's depth, the pass comparing them)                   +2.4
  // 234  viewshed's several observers                                                             +0.4
  // 236  surface under a point (the solid scene's depth read back, map.pickSurface)               +0.7
  // 238  viewshed's cones drawn in 3D                                                             +1.3
  // 240  request headers by URL prefix, the vertical surface query                                +1.2
  // 242  swipe, relief at a position (+0.4), street-level camera (+0.5)                           +0.9
  // 246  camera settling on a mesh without relief                                                 +0.4
  // 247  vector tiles drawn as geometry (fills and lines on the relief, picking, prisms)          +15
  // 263  their buildings (fill-extrusion layers raised into blocks)                               +3.4
  // 267  sun's shadows (its depth map, the pass over the screen)                                  +2
  // 270  night (its tint, the lit windows and streets)                                            +2.4
  // 272  flow layers, labels over the ground                                                      +4.3
  // 277  flows' fields mixed from hour to hour                                                    +0.4
  // 278  flows' weights, their next hour promoted                                                 +0.1
  // 279  texts along the bends of their lines, labels fading                                      +4
  // 284  vector tiles' line joins and offset                                                      +2
  // 287  vector tiles' circles, fill patterns                                                     +3.5
  // 291  lines' blur, fills' and lines' translations                                              +0.6
  // 292  lines' and buildings' patterns, fills' patterns over the relief                          +1.2
  // 294  buildings' roofs (planes rising from their edges, built over the whole outline)          +5.5
  // 300  sun's light colored by its altitude, shadows softer far away                             +0.5
  // 301  roofs over concave outlines (cut into convex parts)                                      +2.7
  // 304  labels hidden by the buildings (the solid scene's depth on demand)                       +1.1
  // 305  buildings' facades, labels hidden without wavering                                      +0.6
  // 306  a large tile's blocks uploaded a part at a time over several frames                      +1
  // 307  turns and tilts around the point grabbed (a roof, a mesh)                                +0.5
  // 308  lines in space: the heights of their pieces                                              +1.3
  // 309  a raster stack on its finest source's tiles, ground layers with no raster layer under them, the drapes
  //      rebuilt for the relief under them only, the translucent lines and buildings of a vector tile by
  //      sublayer, one camera depth a frame                                                       +1.3
  // 310  circles and model instances placed exact (their offsets in two parts), ground layers across the antimeridian +0.4
  // 311  a network's halo at half the resolution (its target, the pass laying it over the frame)  +1
  // 311.5 the raster tiles' bookkeeping moved to the crate shared with the engine on wgpu (inlined otherwise) +0.5
  // 312.5 the feature styles and the labels' placement moved to the crate shared with the engine on wgpu      +0.1
  // 313  the network's style and the flows' particles moved to the crate shared with the engine on wgpu        +0.1
  'isard_core_bg.wasm': 313,
  /** The engine with 3D Tiles, loaded for the first 3D Tiles layer */
  // 341  icons of the symbol layers                                                               +1.9
  // 348  custom layers, glTF models (one draw for their instances, picked)                        +7.5
  // 356  point clouds: 3D Tiles points (+12), the COPC layer (+28; its LAZ decoder is the point
  //      cloud module below)                                                                      +40
  // 404  picking of 3D Tiles features and their properties                                        +12
  // 416  panoramas (images projected onto the scene, a backdrop sphere)                           +3.5
  // 420  vector tiles drawn as geometry                                                           +14.5
  // 435  their buildings                                                                          +3.4
  // 439  sun's shadows                                                                            +2
  // 442  night                                                                                    +2.4
  // 445  lights in the swipe, colors checked for translucency                                     +0.4
  // 446  flow layers, labels over the ground                                                      +5
  // 452  flows' fields mixed from hour to hour                                                    +0.4
  // 453  flows' weights, their next hour promoted                                                 +0.1
  // 454  texts along the bends of their lines, labels fading                                      +4
  // 459  vector tiles' line joins and offset                                                      +2
  // 461  night's streets darker than the roofs (the sky they see)                                 +0.2
  // 462  vector tiles' circles, fill patterns                                                     +2.5
  // 465  lines' blur, translations                                                                +0.6
  // 466  lines' and buildings' patterns, fills' patterns over the relief                          +1.4
  // 468  buildings' roofs                                                                         +6
  // 475  sun's light colored by its altitude, shadows softer far away                             +0.5
  // 476  roofs over concave outlines                                                              +2.7
  // 479  labels hidden by the buildings                                                           +1.1
  // 480  buildings' facades, labels hidden without wavering                                      +0.6
  // 481  models' instances placed by the GPU (their frames in the vertex shader)                  +0.1
  // 482  a large tile's blocks uploaded a part at a time over several frames                      +1
  // 483  shaders' pattern placement shared (one GLSL helper, prefixed to more programs)           +0.1
  // 484  raster requests that hang given up, failed tiles asked again on a still map              +0.8
  // 485  turns and tilts around the point grabbed (a roof, a mesh)                                +0.6
  // 486  lines in space: the heights of their pieces                                              +1.5
  // 488  3D Tiles' depth passes: their own program, the tiles out of the view left out             +0.3
  // 488  a raster stack on its finest source's tiles, ground layers with no raster layer under them  +0.5
  // 489  the drapes rebuilt for the relief under them only, the translucent lines and buildings of a vector tile by
  //      sublayer, one camera depth a frame                                                       +0.7
  // 490  3D Tiles' and point clouds' decoders bounded by their data (property tables, strips and fans, COPC pages)  +1.9
  // 492  circles and model instances placed exact (their offsets in two parts), ground layers across the antimeridian +0.4
  // 495  rasters draped on the 3D Tiles' roofs (a page table a tile, the drape in the tile's frame)    +2.5
  // 495.5 a network's halo at half the resolution                                                +1
  // 496  the raster tiles' bookkeeping moved to the crate shared with the engine on wgpu         +2
  // 498.5 the feature styles and the labels' placement moved to the crate shared with the engine on wgpu  +0.1
  // 499  the network's style and the flows' particles moved to the crate shared with the engine on wgpu    +0.4
  // 493.5 the decoding workers' entry points moved to the 3D Tiles module                         -5.5
  'isard_bg.wasm': 493.5,
  /** The point cloud module (the LAZ decoder of COPC), loaded by the decoding workers with the first point cloud */
  'isard_points_bg.wasm': 46,
  /** The 3D Tiles module (a tile's content decoded for the GPU: b3dm, glb, pnts, meshopt), loaded by the decoding
   * workers with the first tile */
  'isard_tiles3d_bg.wasm': 66,
  /** The tessellation module (the vector tiles of `vectors()` triangulated and their lines cut, as the engine would on
   * the main thread), loaded by the basemap workers with the first tile of geometry */
  // 36  buildings extruded there too (earcut's roofs, the walls)                                  +2.5
  // 37  bends of the lines' pieces (for their joins and offset)                                   +0.6
  // 38  buildings' roofs                                                                          +5.7
  // 44  roofs over concave outlines                                                               +2.7
  'isard_tess_bg.wasm': 47,
  /** The grid module (GRIB2 and NetCDF files read into grids, `map.readGrids`), loaded by the basemap workers with the
   * first file: most of it the standard library's formatting and parsing of numbers (CF dates, the grids' JSON) */
  // 59  wind of a city's streets (the buildings on a grid, the potential flow round them)         +7
  // 66  GRIB2's CCSDS packing (AROME's, ECMWF's open data)                                        +2.4
  // 68.5 NetCDF's records and GRIB2's packings bounded by their data, NetCDF's longitudes going west    +1.5
  'isard_grid_bg.wasm': 70.5,
  /** The package's modules (dist/*.js but the workers), all together; each gzipped on its own here, smaller minified
   * in an application's bundle, and many in it only when imported */
  // 61   equirectangular grid (the Moon)                                                          +2
  // 64   OpenFreeMap basemaps, Terrarium relief, credits by source, Géoplateforme helpers         +5.5
  // 71   map split in modules (+2), labels kept per tile, relief and reprojection in workers (+3) +5
  // 79   other CRSs and rasters in any tile grid (+8), WMTS capabilities, KML, GPX, TopoJSON (+8.5)+16.5
  // 97   icons of the symbol layers (sprites, icon atlas, icon layout and fit to the text)        +7
  // 104  point clouds (their handle, the CRS of a WKT, the palette of the classes)                +1.7
  // 111  PMTiles (the archive reader, `addPmtiles`, the plain style of vector archives)           +5.5
  // 118  request headers, swipe, 3D panels, surface queries                                       +1
  // 120  panoramas (their positions, attitudes and calibrations)                                  +1.3
  // 124  IGN presets and helpers, assets' folder, declarative layers (deprecated forms removed)   +3
  modules: 128,
  /** The engines' JavaScript bindings (wasm-bindgen), its doc comments included: wasm-bindgen copies them as JSDoc */
  // 38    icon atlas                                                                              +0.2
  // 39    point clouds (their methods, the point cloud module's bindings)                         +2.5
  // 44    request headers, surface queries, 3D Tiles features, relief at a position               +0.5
  // 46    doc comments of every export                                                            +2.5
  // 50    vector tiles drawn as geometry                                                          +1.5
  // 52    flow layers                                                                             +0.9
  // 53.5  flows' weights, their next hour promoted                                                +0.5
  // 55    vector tiles' roofs                                                                     +0.2
  // 55.5  extrusion layers' roofs                                                                 +0.1
  // 56    a large tile's blocks uploaded a part at a time                                         +0.1
  // 56.5  3D Tiles' features colored by the page (setTiles3dFeatureColors)                        +0.2
  // 57    vector tiles' reach toward the horizon (the map's quality)                              +0.05
  // 57.5  the canvas's antialias, a network's halo at half the resolution (isEnabled)              +0.1
  bindings: 57.6,
  /** The decoding worker (3D Tiles, glTF, COPC), with the bindings of the modules it runs */
  // 13  COPC chunks (their range requests, the point cloud module's bindings)                     +1.4
  // 15  bindings of the vector tiles drawn as geometry                                            +0.2
  // 16  extrusion layers' roofs                                                                   +0.1
  // 4.5 the 3D Tiles module's bindings in place of the engine's                                  -12
  'decoder.worker.js': 4.5,
  /** The basemap worker (vector tiles rasterized, cut and styled; labels, trees, relief) */
  // 8.6   raster layers of a style, flat extrusions, line gaps, zoom expressions of text sizes
  // 9.2   PNG relief decoded, equirectangular rasters reprojected                                 +1.3
  // 11    icons of the labels                                                                     +0.7
  // 11.8  PMTiles archives (`pmtiles://` sources)                                                 +1.6
  // 13.5  polygons of vector tiles for extrusions                                                 +0.4
  // 14    fills and lines of the vector tiles cut for the engine                                  +1.2
  // 15.5  bindings of the tessellation module                                                     +1.1
  // 17    trees scattered over the woods                                                          +0.6
  // 18    their cells bounded per tile                                                            +0.1
  // 18.5  grid module's bindings, the grids read there                                            +0.8
  // 19.5  streets' buildings laid on their grid (`streetWind`)                                    +0.4
  // 20    texts along lines every `symbol-spacing`                                                +0.3
  // 21    buildings' roofs (`roof:shape` read)                                                    +0.1
  // 21.5  labels on the roofs of the buildings they stand in                                      +0.5
  // 22    landmarks: the buildings holding a theatre, a museum, a church…                        +0.1
  // 22.5  street lamps placed along the streets                                                  +0.3
  // 23    street furniture from the points of interest, benches along the paths                  +0.7
  // 24    helpers shared (tile URLs, roofs read, things beside a line): less compressible        +0.1
  'basemap.worker.js': 24.5,
} as const;

const root = join(import.meta.dir, '..');
const dist = join(root, 'packages/isard/dist');

const measure = (files: string[]): { raw: number; gzip: number } =>
  files.reduce(
    ({ raw, gzip }, file) => {
      const bytes = readFileSync(join(dist, file));

      return { raw: raw + bytes.length, gzip: gzip + Bun.gzipSync(bytes, { level: 9 }).length };
    },
    { raw: 0, gzip: 0 },
  );

/** Prints the sizes against their budgets; false if one is over */
export const checkSizes = (): boolean => {
  const modules = [...new Bun.Glob('*.js').scanSync(dist)].filter((file) => !file.endsWith('.worker.js')).sort();
  const groups: Record<keyof typeof BUDGETS, string[]> = {
    'isard_core_bg.wasm': ['isard_core_bg.wasm'],
    'isard_bg.wasm': ['isard_bg.wasm'],
    'isard_points_bg.wasm': ['isard_points_bg.wasm'],
    'isard_tiles3d_bg.wasm': ['isard_tiles3d_bg.wasm'],
    'isard_tess_bg.wasm': ['isard_tess_bg.wasm'],
    'isard_grid_bg.wasm': ['isard_grid_bg.wasm'],
    modules,
    bindings: ['wasm/isard_core.js', 'wasm/isard.js', 'wasm/isard_points.js'],
    'decoder.worker.js': ['decoder.worker.js'],
    'basemap.worker.js': ['basemap.worker.js'],
  };
  const kb = (bytes: number) => `${(bytes / 1024).toFixed(1)} KB`;

  console.log('size (gzipped, budget)');

  const overs = (Object.entries(groups) as [keyof typeof BUDGETS, string[]][]).map(([name, files]) => {
    const { raw, gzip } = measure(files);
    const budget = BUDGETS[name] * 1024;
    const over = gzip > budget;
    const label = name === 'modules' ? `${files.length} modules` : name;

    console.log(
      `  ${label.padEnd(20)} ${kb(raw).padStart(10)} raw ${kb(gzip).padStart(10)} gzip / ${kb(budget)}${over ? '  OVER BUDGET' : ''}`,
    );

    return over;
  });
  const ok = overs.every((over) => !over);

  if (!ok) console.error('A size is over its budget: see scripts/size.ts to raise it deliberately');

  return ok;
};

if (import.meta.main && !checkSizes()) process.exit(1);
