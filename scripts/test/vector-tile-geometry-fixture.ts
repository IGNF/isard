/**
 * Writes the characterization of a vector tile's geometry, `tests/fixtures/vector-tile-geometry.json`: what the basemap
 * worker's `vectors` job gives the engine for the features of `vectorTiles().vectors()` — their fills, lines, circles
 * and buildings cut to the tile in Mercator, then made ready for the GPU (the mesh) — on tiles the visual tests
 * recorded (`tests/visual/fixtures/`), at their level, past the source's deepest (overzoom, 1 to 4 levels, at the middle
 * and the corners), at the world's west and east edges (x = 0, x = 2^z − 1), with roofs generated and boxes of 3D
 * buildings, flat and with the prisms of the relief. Each array is kept as its length, a hash of its bytes and its sum
 * (`vector-tile-geometry-fingerprint.ts`).
 *
 * Recorded once from the former cut (the worker's TypeScript, `decoding/basemap/geometry.ts` `tileVectors`, then the
 * vector tiles module's `tessellateVectorTile`, commit dfc84e36), before the cut was ported to Rust: it is what the port
 * must give again, bit for bit, not a reference of its own.
 *
 *   bun scripts/test/vector-tile-geometry-fixture.ts
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { raisedLayers, tessellate, tileVectors } from '../../packages/typescript/src/decoding/basemap/geometry.ts';
import { vectorTilesModule } from '../../packages/typescript/src/decoding/basemap/module.ts';
import { renderers } from '../../packages/typescript/src/decoding/basemap/tiles.ts';
import { vectorKind } from '../../packages/typescript/src/style/vectorstyle.ts';
import initVectorTiles from '../../packages/typescript/src/wasm/isard_vector_tiles.js';
import { fingerprint } from '../../packages/typescript/test/decoding/vector-tile-geometry-fingerprint.ts';

const root = join(import.meta.dir, '../..');
const gunzipped = (file: string) => new Uint8Array(gunzipSync(readFileSync(join(root, file))));

const LIBERTY = 'tests/visual/fixtures/1ccbbe201f3da17e3387.gz';
const PLAN_IGN = 'tests/visual/fixtures/ef7edac9aac7e5fdffd3.gz';
const POSITRON = 'tests/visual/fixtures/e313979dcb8dc34d5fa0.gz';
/** Paris at z14, OpenFreeMap's and PLAN IGN's */
const PARIS = 'tests/visual/fixtures/b2d19b54710781f19f62.gz';
const PARIS_IGN = 'tests/visual/fixtures/89b67950a7878321de96.gz';
/** The Alps at z12, the world at z1 (its north-west tile), the sea off Brittany at z14 */
const ALPES = 'tests/visual/fixtures/e6f9d25cca85d76cdef3.gz';
const WORLD = 'tests/visual/fixtures/1bd82b99cb537302d8b6.gz';
const SEA = 'tests/visual/fixtures/061d47c20ed88a75358c.gz';

/** Where 3D buildings stand in the middle of Paris's tile (west, south, east, north, degrees): its raised buildings
 * there left out */
const COVERED = [2.335, 48.855, 2.345, 48.862];

interface Case {
  name: string;
  style: string;
  tile: string;
  /** Where the source tile is (what the tile's bytes are served as) */
  source: [number, number, number];
  /** The tile cut: the source tile or one past it */
  at: [number, number, number];
  roofs?: 'data' | 'generated' | 'flat';
  covered?: number[];
  prism?: boolean;
}

/** The tile `d` levels past the source's, at column and row (`i`, `j`) of the `2^d` across it holds */
const deeper = ([z, x, y]: [number, number, number], d: number, i: number, j: number): [number, number, number] => [
  z + d,
  x * 2 ** d + i,
  y * 2 ** d + j,
];

const paris: [number, number, number] = [14, 8298, 5636];
const CASES: Case[] = [
  { name: 'Liberty, Paris', style: LIBERTY, tile: PARIS, source: paris, at: paris },
  ...[1, 2, 3, 4].map((d) => ({
    name: `Liberty, Paris, ${d} deeper, its middle`,
    style: LIBERTY,
    tile: PARIS,
    source: paris,
    at: deeper(paris, d, (2 ** d) >> 1, (2 ** d) >> 1),
  })),
  {
    name: 'Liberty, Paris, 4 deeper, its north-west corner',
    style: LIBERTY,
    tile: PARIS,
    source: paris,
    at: deeper(paris, 4, 0, 0),
  },
  {
    name: 'Liberty, Paris, 4 deeper, its south-east corner',
    style: LIBERTY,
    tile: PARIS,
    source: paris,
    at: deeper(paris, 4, 15, 15),
  },
  {
    name: 'Liberty, Paris, roofs generated, 3D buildings in its middle, with the prisms',
    style: LIBERTY,
    tile: PARIS,
    source: paris,
    at: paris,
    roofs: 'generated',
    covered: COVERED,
    prism: true,
  },
  { name: 'PLAN IGN, Paris', style: PLAN_IGN, tile: PARIS_IGN, source: paris, at: paris },
  {
    name: 'PLAN IGN, Paris, 4 deeper, its middle, with the prisms',
    style: PLAN_IGN,
    tile: PARIS_IGN,
    source: paris,
    at: deeper(paris, 4, 8, 8),
    prism: true,
  },
  { name: 'Liberty, the Alps', style: LIBERTY, tile: ALPES, source: [12, 2123, 1474], at: [12, 2123, 1474] },
  { name: 'Positron, the world, x = 0', style: POSITRON, tile: WORLD, source: [1, 0, 0], at: [1, 0, 0] },
  // The same bytes served as the east tile: the cut at the world's east edge
  { name: 'Positron, the world, x = 2^z − 1', style: POSITRON, tile: WORLD, source: [1, 1, 0], at: [1, 1, 0] },
  {
    name: 'Positron, the sea, 2 deeper',
    style: POSITRON,
    tile: SEA,
    source: [14, 8320, 5945],
    at: deeper([14, 8320, 5945], 2, 1, 2),
  },
];
/** The source's deepest level (OpenFreeMap's, and PLAN IGN's as these cases cut it) and the deepest cut */
const SOURCE_MAX_ZOOM = 14;
const DEEPEST = 18;

const bytes = new Map<string, Uint8Array>();

globalThis.fetch = (async (url: string) => {
  const found = bytes.get(String(url));

  return found ? new Response(found) : new Response(null, { status: 404 });
}) as typeof fetch;
vectorTilesModule.url = 'unused';
vectorTilesModule.ready = initVectorTiles({
  module_or_path: readFileSync(join(root, 'packages/typescript/src/wasm/isard_vector_tiles_bg.wasm')),
}).then(() => true);
await vectorTilesModule.ready;

const cases = [];

for (const [id, c] of CASES.entries()) {
  const style = JSON.parse(new TextDecoder().decode(gunzipped(c.style))) as { layers: { type: string }[] };
  const [sz, sx, sy] = c.source;
  const [z, x, y] = c.at;

  bytes.set(`mem://${c.tile}/${sz}/${sx}/${sy}`, gunzipped(c.tile));

  const renderer = {
    tiles: `mem://${c.tile}/{z}/{x}/{y}`,
    maxzoom: SOURCE_MAX_ZOOM,
    layers: style.layers.filter((l) => vectorKind(l as never) !== undefined),
    rasters: {},
    sprites: [],
    patterns: new Map(),
  };

  renderers.set('k', renderer as never);
  const work = {
    type: 'vectors',
    key: 'k',
    z,
    x,
    y,
    deepest: DEEPEST,
    roofs: c.roofs ?? 'data',
    covered: c.covered ?? [],
    id,
  } as const;
  const tile = await tileVectors(renderer as never, work as never);

  if (!tile) throw new Error(`${c.name}: no tile`);

  const prism = c.prism === true;
  const mesh = tessellate(tile, raisedLayers(renderer as never), prism);

  if (!mesh) throw new Error(`${c.name}: no mesh`);

  const { fills, lines, circles } = tile;

  cases.push({
    ...c,
    roofs: work.roofs,
    covered: work.covered,
    prism,
    geometry: {
      'fills.points': fingerprint(fills.points),
      'fills.ringStart': fingerprint(fills.ringStart),
      'fills.polygonStart': fingerprint(fills.polygonStart),
      'fills.feature': fingerprint(fills.feature),
      'fills.fillStart': fingerprint(fills.fillStart),
      'fills.roofs': fingerprint(fills.roofs ?? new Uint8Array()),
      'fills.roofHeights': fingerprint(fills.roofHeights ?? new Float32Array()),
      'fills.roofOutlines': fingerprint(fills.roofOutlines ?? new Float64Array()),
      'fills.roofOutlineStart': fingerprint(fills.roofOutlineStart ?? new Uint32Array()),
      'fills.roofMetres': fills.roofMetres ?? 0,
      'lines.points': fingerprint(lines.points),
      'lines.start': fingerprint(lines.start),
      'lines.feature': fingerprint(lines.feature),
      'lines.lineStart': fingerprint(lines.lineStart),
      'circles.points': fingerprint(circles?.points ?? new Float64Array()),
      'circles.feature': fingerprint(circles?.feature ?? new Uint32Array()),
      'circles.circleStart': fingerprint(circles?.circleStart ?? new Uint32Array()),
      tile: Array.from(tile.tile ?? []),
      sublayer: fingerprint(tile.sublayer),
      styles: fingerprint(tile.styles),
    },
    mesh: {
      vertices: fingerprint(mesh.vertices),
      indices: fingerprint(mesh.indices),
      fillRanges: fingerprint(mesh.fillRanges),
      prism: mesh.prism,
      pieces: fingerprint(mesh.pieces),
      lineTable: fingerprint(mesh.lineTable),
      lineRanges: fingerprint(mesh.lineRanges),
      blocks: fingerprint(mesh.blocks),
      blockIndices: fingerprint(mesh.blockIndices),
      blockRanges: fingerprint(mesh.blockRanges),
      bounds: Array.from(mesh.bounds),
    },
  });
}

writeFileSync(
  join(root, 'tests/fixtures/vector-tile-geometry.json'),
  `${JSON.stringify(
    {
      $comment:
        'Made by scripts/test/vector-tile-geometry-fixture.ts from the former TypeScript cut (commit dfc84e36): a characterization, never edited by hand',
      sourceMaxZoom: SOURCE_MAX_ZOOM,
      deepest: DEEPEST,
      cases,
    },
    null,
    1,
  )}\n`,
);
console.log(`tests/fixtures/vector-tile-geometry.json: ${cases.length} tiles`);
process.exit(0);
