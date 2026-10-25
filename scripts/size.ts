/**
 * Size budget of what the package ships, run at the end of `bun run build` (so by the checks too): the gzipped size
 * of the engines, of the package's modules, of the engines' bindings and of the workers, printed, and the build failed
 * if one is over its budget. `bun scripts/size.ts` checks the last build again.
 *
 * The budgets are about 5 % above the sizes measured when they were set: a growth is a decision, not an accident. To
 * raise one deliberately, set it to the new gzipped size printed by the build plus about 5 %, in the commit that makes
 * the code bigger (and say why); update the sizes quoted in the README and the guide if they change.
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

/** Budgets: gzipped KB (1024 bytes, gzip level 9), set on 2026-10-17, the point clouds and PMTiles on 2026-10-19 */
const BUDGETS = {
  /** The engine maps load first, without 3D Tiles */
  // 225 until the icons of the symbol layers (their atlas, their quads beside the glyphs, the placement of a text and
  // its icon), about 1.9 KB, in both engines; 228 until the custom layers (the page's WebGL called within the frame,
  // the matrices of its local frames, the WebGL state set back after it), about 1.9 KB, in both engines; 230 until
  // the viewshed (its depth cube, the screen's depth, the pass comparing them), about 2.4 KB, in both engines; 234
  // until its several observers (an accumulation target, the pass tinting from it), about 0.4 KB, in both engines; 236
  // until the surface under a point (the solid scene's depth read back, map.pickSurface), about 0.7 KB; 238 until the
  // viewshed's cones drawn in 3D (their edges widened on screen), about 1.3 KB; 240 until the request headers by URL
  // prefix (setRequestHeaders) and the vertical surface query, about 1.2 KB; 242 until the swipe (its columns of the
  // canvas per layer) and the relief at a position, about 0.4 KB; the street-level camera, about 0.5 KB (the
  // panoramas are in the engine with 3D Tiles only); 246 until the camera settling on a mesh without relief (the
  // lowest surface around the center, a block of pixels read at once), about 0.4 KB; 247 until the vector tiles drawn
  // as geometry (their tiles of fills and lines on the relief, the style layers in order, their picking, their prisms
  // held to the ground's range over each tile), about 15 KB; 263 until their buildings (the style's fill-extrusion
  // layers raised into blocks in the tiles), about 3.4 KB; 267 until the sun's shadows (its depth map, the pass over
  // the screen), about 2 KB; 270 until the night (its tint, the lit windows and streets), about 2.4 KB; 272 until the
  // flow layers (particles carried by a wind, their trails) and the labels over the ground, about 4.3 KB; 277 until the
  // flows' fields mixed from hour to hour, about 0.4 KB; 278 until the flows' weights, their next hour promoted and
  // their trails drawn for the particles that move, about 0.1 KB; 279 until the texts along the bends of their lines
  // (each glyph placed along it) and the labels fading in and out, about 4 KB; 284 until the vector tiles' lines joined
  // as `line-join` says and offset (`line-offset`), about 2 KB; 287 until the vector tiles' circles (their points, the
  // circle program) and fill patterns (from the icon atlas, fading between zooms), about 3.5 KB; 291 until the lines'
  // blur and the fills' and lines' translations, about 0.6 KB; 292 until the lines' and buildings' patterns and the
  // fills' over the relief (the ground's depth on demand), about 1.2 KB; 294 until the buildings' roofs (hipped,
  // gabled, pyramidal, mansard: the planes rising from their edges, fitted into their height, built over a building's
  // whole outline then cut to the tile), about 5.5 KB; 300 until the sun's light colored by its altitude and the
  // shadows softer far away, about 0.5 KB; 301 until the roofs over concave outlines (cut into convex parts at their
  // inward corners), about 2.7 KB; 304 until the labels hidden by the buildings (the solid scene's depth on demand,
  // read at each label's anchor), about 1.1 KB; 305 until the placement leaving out the labels hidden (their visibility
  // drawn and read back without waiting for the GPU), about 1.7 KB, and the buildings' facades, about 0.7 KB
  'isard_core_bg.wasm': 307,
  /** The engine with 3D Tiles, loaded for the first 3D Tiles layer */
  // 341 until the icons of the symbol layers, about 1.9 KB; 348 until the custom layers and the glTF models (their
  // instances drawn in one call, their file decoded and uploaded as a 3D Tiles tile, picked), about 7.5 KB; 356 until
  // the point clouds, about 40 KB: the 3D Tiles points (pnts, glTF points, their program, about 12 KB) and the COPC
  // layer (its head, hierarchy pages, octree traversal within a point budget, the grids positioning its points, its
  // requests to the workers held to a rate, Eye-Dome Lighting, picking, about 28 KB); its LAZ decoder is the point
  // cloud module below, not in the engines (the core engine does not change); 404 until the picking of 3D Tiles
  // features and their properties (EXT_mesh_features, EXT_structural_metadata, b3dm batch tables), about 12 KB;
  // 416 until the panoramas (their images projected onto the scene, a backdrop sphere), about 3.5 KB; 420 until the
  // vector tiles drawn as geometry, about 14.5 KB; 435 until their buildings, about 3.4 KB; 439 until the sun's shadows,
  // about 2 KB; 442 until the night, about 2.4 KB; 445 until the lights in the swipe and the colors' end checked for
  // translucency, about 0.4 KB; 446 until the flow layers and the labels over the ground, about 5 KB; 452 until the
  // flows' fields mixed from hour to hour, about 0.4 KB; 453 until the flows' weights, their next hour promoted and
  // their trails drawn for the particles that move, about 0.1 KB; 454 until the texts along the bends of their lines and
  // the labels fading, about 4 KB; 459 until the vector tiles' line joins and offset, about 2 KB; 461 until the night's
  // streets darker than the roofs (the sky they see, from the sun's map drawn from above), about 0.2 KB; 462 until the
  // vector tiles' circles and fill patterns, about 2.5 KB; 465 until the lines' blur and the translations, about 0.6 KB;
  // 466 until the lines' and buildings' patterns and the fills' over the relief, about 1.4 KB; 468 until the buildings'
  // roofs, about 6 KB; 475 until the sun's light colored by its altitude and the shadows softer far away, about 0.5 KB;
  // 476 until the roofs over concave outlines, about 2.7 KB; 479 until the labels hidden by the buildings, about 1.1 KB;
  // 480 until the placement leaving them out, about 1.7 KB, and the buildings' facades, about 0.7 KB
  'isard_bg.wasm': 482,
  /** The point cloud module (the LAZ decoder of COPC), loaded by the decoding workers with the first point cloud */
  'isard_points_bg.wasm': 46,
  /** The tessellation module (the vector tiles of `vectors()` triangulated and their lines cut, as the engine would on
   * the main thread), loaded by the basemap workers with the first tile of geometry */
  // 36 until the buildings extruded there too (earcut's roofs, the walls), about 2.5 KB; 37 until the bends of the
  // lines' pieces (the directions around them, for their joins and offset), about 0.6 KB; 38 until the buildings' roofs,
  // about 5.7 KB; 44 until the roofs over concave outlines, about 2.7 KB
  'isard_tess_bg.wasm': 47,
  /** The grid module (GRIB2 and NetCDF files read into grids, `map.readGrids`), loaded by the basemap workers with the
   * first file: most of it the standard library's formatting and parsing of numbers (CF dates, the grids' JSON) */
  // 59 until the wind of a city's streets (the buildings laid on a grid, the potential flow round them), about 7 KB;
  // 66 until GRIB2's CCSDS packing (AROME's, ECMWF's open data: the CCSDS 121.0-B decoder), about 2.4 KB
  'isard_grid_bg.wasm': 69,
  /** The package's modules (dist/*.js but the workers), all together */
  // 61 until the equirectangular grid (the Moon), about 2 KB; 64 until the OpenFreeMap basemaps, the Terrarium decoding
  // of the worldwide relief, the credits by source, the glyphs of a style and the Géoplateforme helpers, about 5.5 KB;
  // 71 until the map split in modules (engine loading, settings, animations; Web Mercator and the LRU cache shared with
  // the worker), each gzipped on its own here, about 2 KB (nothing in an application's bundle), the basemap's labels
  // kept per tile, the relief and reprojection handed to the workers, about 3 KB (1.3 KB minified in a bundle); 79
  // until the data in other CRSs and the vector formats, about 16.5 KB here: the CRSs (Lambert-93, CC zones, UTM) and
  // the reprojection of rasters in any tile grid in place of the equirectangular one, about 8 KB (3.7 KB minified in a
  // bundle, the GeoJSON of the feature layers reprojected included); the WMTS capabilities, the XML reader, KML, GPX
  // and TopoJSON, about 8.5 KB, each a module of its own, in a bundle only when imported; 97 until the icons of the
  // symbol layers (the sprites, the icon atlas, the layout of an icon and its fit to the text, the icons of the
  // labels), about 7 KB here (3.3 KB minified in a bundle)
  // 104 until the point clouds (their handle, the CRS of a WKT, the palette of the classes), about 1.7 KB
  // 111 until PMTiles (the archive reader: header, directories, Hilbert tile ids, ranges, gzip; `addPmtiles`, the
  // plain style of vector archives, the raster loader), about 5.5 KB here (its comments included), in a bundle only
  // when used; 118 until the request headers, the swipe, the 3D panels (Panel) and the surface queries, about 1 KB;
  // 120 until the panoramas (their positions, attitudes and calibrations read), about 1.3 KB
  // 124 until the presets and helpers of the IGN's data, the assets' folder, the declarative layers and the grouped
  // methods, about 3 KB (the deprecated forms removed at 1.0 take some back)
  modules: 128,
  /** The engines' JavaScript bindings (wasm-bindgen) */
  // 38 until the icon atlas, about 0.2 KB
  // 39 until the point clouds: their methods and the point cloud module's bindings, about 2.5 KB; 44 until the
  // request headers, the surface queries, the 3D Tiles features and the relief at a position, about 0.5 KB; 46 until
  // the doc comments of every export, which wasm-bindgen copies into the bindings as JSDoc, about 2.5 KB (no code); 50
  // until the vector tiles drawn as geometry (their exports), about 1.5 KB; 52 until the flow layers' exports, about
  // 0.9 KB; 53.5 until the flows' weights and their next hour promoted (two exports, mostly their doc), about 0.5 KB;
  // 55 until the vector tiles' roofs (their arrays and doc), about 0.2 KB; 55.5 until the extrusion layers' roofs (their
  // arrays), about 0.1 KB
  bindings: 56,
  // 13 until the COPC chunks (their range requests, the point cloud module's bindings), about 1.4 KB; 15 until the
  // engine's bindings of the vector tiles drawn as geometry, which it bundles, about 0.2 KB; 16 until the extrusion
  // layers' roofs (the engine's bindings), under 0.1 KB
  'decoder.worker.js': 16.5,
  // 8.6 until the raster layers of a style, flat extrusions, line gaps and zoom expressions of text sizes; 9.2 until
  // the PNG relief decoded and the equirectangular rasters reprojected in the workers, about 1.3 KB; 11 until the icons
  // of the labels (their properties, icons alone along lines, the layers past the source's deepest level), 0.7 KB
  // 11.8 until the tiles of PMTiles archives (`pmtiles://` sources: the reader, its directories cached), 1.6 KB; 13.5
  // until the polygons of vector tiles for extrusions (buildings), about 0.4 KB; 14 until the fills and lines of the
  // vector tiles cut for the engine (clipped to the tile, styled per feature), about 1.2 KB; 15.5 until the bindings
  // of the tessellation module (the tiles of geometry made ready for the GPU in the workers), about 1.1 KB; 17 until
  // the trees scattered over the woods of the tiles, about 0.6 KB; 18 until their cells bounded per tile, about 0.1 KB
  // 18.5 until the grid module's bindings and the grids read there (`map.readGrids`), about 0.8 KB; 19.5 until the
  // streets' buildings laid on their grid (`streetWind`), about 0.4 KB; 20 until the texts along lines every
  // `symbol-spacing` with the line around them, about 0.3 KB; 21 until the buildings' roofs (`roof:shape` read), about
  // 0.1 KB; 21.5 until the labels on the roofs of the buildings they stand in (the buildings found through a grid),
  // about 0.5 KB
  'basemap.worker.js': 22,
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
