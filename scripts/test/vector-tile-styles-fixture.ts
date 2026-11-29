/**
 * Writes the characterization of the vector tiles' styles, `tests/fixtures/vector-tile-styles.json`: the texels the
 * engine draws the features of `vectorTiles().vectors()` with, per sublayer (`vector-tile-styles-fingerprint.ts`), on
 * tiles the visual tests recorded (`tests/visual/fixtures/`), at their level and past the source's deepest (z16, z18).
 * Recorded once from the former evaluation (the basemap worker's TypeScript, `decoding/basemap/geometry.ts`
 * `tileVectors`, commit 66eff503), before the evaluation was ported to Rust: it is what the port must give again, not
 * a reference of its own. Its patterns are placed in the atlas at made-up places (`PATTERN_PLACE`), the same in the
 * Rust test.
 *
 *   bun scripts/test/vector-tile-styles-fixture.ts
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { placePatterns } from '../../packages/typescript/src/cartography/vectortiles/vectors.ts';
import { tileVectors } from '../../packages/typescript/src/decoding/basemap/geometry.ts';
import { vectorTilesModule } from '../../packages/typescript/src/decoding/basemap/module.ts';
import { vectorKind } from '../../packages/typescript/src/style/vectorstyle.ts';
import initVectorTiles from '../../packages/typescript/src/wasm/isard_vector_tiles.js';
import { sublayerSums } from '../../packages/typescript/test/decoding/vector-tile-styles-fingerprint.ts';

const root = join(import.meta.dir, '../..');
const gunzipped = (file: string) => new Uint8Array(gunzipSync(readFileSync(join(root, file))));

/** The style, the tile and where it is, the source's deepest level, the levels deeper it is cut at */
const CASES = [
  [
    'Liberty',
    'tests/visual/fixtures/1ccbbe201f3da17e3387.gz',
    'tests/visual/fixtures/b2d19b54710781f19f62.gz',
    [14, 8298, 5636],
    [0, 2, 4],
  ],
  [
    'PLAN IGN, standard',
    'tests/visual/fixtures/ef7edac9aac7e5fdffd3.gz',
    'tests/visual/fixtures/89b67950a7878321de96.gz',
    [14, 8298, 5636],
    [0, 2, 4],
  ],
  [
    'Liberty',
    'tests/visual/fixtures/1ccbbe201f3da17e3387.gz',
    'tests/visual/fixtures/e6f9d25cca85d76cdef3.gz',
    [12, 2123, 1474],
    [0],
  ],
  [
    'Positron',
    'tests/visual/fixtures/e313979dcb8dc34d5fa0.gz',
    'tests/visual/fixtures/1bd82b99cb537302d8b6.gz',
    [1, 0, 0],
    [0],
  ],
  [
    'Positron',
    'tests/visual/fixtures/e313979dcb8dc34d5fa0.gz',
    'tests/visual/fixtures/061d47c20ed88a75358c.gz',
    [14, 8320, 5945],
    [0],
  ],
] as const;
/** The source's deepest level (OpenFreeMap's, and PLAN IGN's as these cases cut it) and the deepest cut */
const SOURCE_MAX_ZOOM = 14;
const DEEPEST = 18;
/** The texel order of the vector tiles' shader, as floats of the 32 the former evaluation gave per feature */
const TEXEL_FLOATS = [0, 2, 3, 4, 5, 6, 1].flatMap((t) => [t * 4, t * 4 + 1, t * 4 + 2, t * 4 + 3]);
/** A made-up place in the atlas of the pattern `k` of a tile's list, and its pixel ratio */
const PATTERN_PLACE = (k: number) => ({
  x: k * 10 + 1,
  y: k * 10 + 2,
  width: k * 10 + 3,
  height: k * 10 + 4,
  pixelRatio: k + 1,
});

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

let id = 0;
const cases = [];

for (const [name, styleFile, tileFile, [z, x, y], deeper] of CASES) {
  const style = JSON.parse(new TextDecoder().decode(gunzipped(styleFile))) as { layers: { type: string }[] };
  const url = `mem://${tileFile}/${z}/${x}/${y}`;

  bytes.set(url, gunzipped(tileFile));

  for (const d of deeper) {
    const n = 2 ** d;
    const at = [z + d, x * n + (n >> 1), y * n + (n >> 1)] as const;
    const renderer = {
      tiles: `mem://${tileFile}/{z}/{x}/{y}`,
      maxzoom: SOURCE_MAX_ZOOM,
      layers: style.layers.filter((l) => vectorKind(l as never) !== undefined),
      rasters: {},
      sprites: [],
      patterns: new Map(),
    };
    const work = { type: 'vectors', key: 'k', z: at[0], x: at[1], y: at[2], deepest: DEEPEST, id: id++ } as const;
    const tile = await tileVectors(renderer as never, work as never);

    if (!tile) throw new Error(`${name} ${at.join('/')}: no tile`);

    const patterns = tile.patterns ?? [];
    const icons = { get: (icon: string) => PATTERN_PLACE(patterns.indexOf(icon)), flush: () => undefined };
    const styles = placePatterns(tile.styles, patterns, icons as never, '');
    const count = tile.sublayer.length;
    const texels = new Float32Array(count * TEXEL_FLOATS.length);

    for (let f = 0; f < count; f += 1) {
      TEXEL_FLOATS.forEach((k, i) => {
        texels[f * TEXEL_FLOATS.length + i] = styles[f * 32 + k] ?? 0;
      });
    }
    cases.push({
      name,
      style: styleFile,
      tile: tileFile,
      source: [z, x, y],
      at,
      patterns,
      sublayers: sublayerSums(texels, tile.sublayer),
    });
  }
}

writeFileSync(
  join(root, 'tests/fixtures/vector-tile-styles.json'),
  `${JSON.stringify({
    $comment:
      'Made by scripts/test/vector-tile-styles-fixture.ts from the former TypeScript evaluation (commit 66eff503): never edited by hand',
    sourceMaxZoom: SOURCE_MAX_ZOOM,
    deepest: DEEPEST,
    /** Every float compared within it, times its magnitude (at least 1) */
    tolerance: 1e-6,
    cases,
  })}\n`,
);
console.log(`tests/fixtures/vector-tile-styles.json: ${cases.length} tiles`);
process.exit(0);
