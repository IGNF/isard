import { afterAll, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { placePatterns } from '../../src/cartography/vectortiles/vectors.ts';
import { tileStyles, tileVectors } from '../../src/decoding/basemap/geometry.ts';
import { vectorTilesModule } from '../../src/decoding/basemap/module.ts';
import { vectorKind } from '../../src/style/vectorstyle.ts';
import initVectorTiles from '../../src/wasm/isard_vector_tiles.js';
import { type SublayerSums, sublayerSums } from './vector-tile-styles-fingerprint.ts';

/** The characterization (`tests/fixtures/vector-tile-styles.json`, `scripts/test/vector-tile-styles-fixture.ts`) */
interface Fixture {
  sourceMaxZoom: number;
  deepest: number;
  tolerance: number;
  cases: {
    name: string;
    style: string;
    tile: string;
    source: number[];
    at: number[];
    patterns: string[];
    sublayers: SublayerSums[];
  }[];
}

const root = join(import.meta.dir, '../../../..');
const fixture = JSON.parse(readFileSync(join(root, 'tests/fixtures/vector-tile-styles.json'), 'utf8')) as Fixture;
const gunzipped = (file: string) => new Uint8Array(gunzipSync(readFileSync(join(root, file))));
const TEXEL_FLOATS = [0, 2, 3, 4, 5, 6, 1].flatMap((t) => [t * 4, t * 4 + 1, t * 4 + 2, t * 4 + 3]);
const PATTERN_PLACE = (k: number) => ({
  x: k * 10 + 1,
  y: k * 10 + 2,
  width: k * 10 + 3,
  height: k * 10 + 4,
  pixelRatio: k + 1,
});

// The tiles served from their recordings, for this file only
const realFetch = globalThis.fetch;

afterAll(() => {
  globalThis.fetch = realFetch;
});
globalThis.fetch = (async (url: string) => {
  const [, file] = /^mem:\/\/(.+)\/\d+\/\d+\/\d+$/.exec(String(url)) ?? [];

  return file ? new Response(gunzipped(file)) : new Response(null, { status: 404 });
}) as typeof fetch;
vectorTilesModule.url = 'unused';
vectorTilesModule.ready = initVectorTiles({
  module_or_path: readFileSync(join(import.meta.dir, '../../src/wasm/isard_vector_tiles_bg.wasm')),
}).then(() => true);
await vectorTilesModule.ready;

describe('the styles of a vector tile, characterized (tests/fixtures/vector-tile-styles.json)', () => {
  test.each(fixture.cases.map((c) => [`${c.name} ${c.at.join('/')}`, c] as const))('%s', async (_, c) => {
    const style = JSON.parse(new TextDecoder().decode(gunzipped(c.style))) as { layers: { type: string }[] };
    const renderer = {
      tiles: `mem://${c.tile}/{z}/{x}/{y}`,
      maxzoom: fixture.sourceMaxZoom,
      layers: style.layers.filter((l) => vectorKind(l as never) !== undefined),
      rasters: {},
      sprites: [],
      patterns: new Map(),
    };
    const [z, x, y] = c.at;
    const work = { type: 'vectors', key: 'k', z, x, y, deepest: fixture.deepest, id: 1 };
    const tile = await tileVectors(renderer as never, work as never);
    const again = await tileStyles(renderer as never, { ...work, styles: true } as never);
    const patterns = tile?.patterns ?? [];
    const icons = { get: (icon: string) => PATTERN_PLACE(patterns.indexOf(icon)), flush: () => undefined };
    const styles = placePatterns(tile?.styles ?? new Float32Array(), patterns, icons as never, '');
    const sublayer = tile?.sublayer ?? new Uint16Array();
    const texels = Float32Array.from({ length: sublayer.length * TEXEL_FLOATS.length }, (_, i) => {
      return styles[Math.floor(i / TEXEL_FLOATS.length) * 32 + (TEXEL_FLOATS[i % TEXEL_FLOATS.length] ?? 0)] ?? 0;
    });
    const sums = sublayerSums(texels, sublayer);
    const far = (a: number[], b: number[], magnitude: number[]) =>
      a.some((v, k) => Math.abs(v - (b[k] ?? 0)) > fixture.tolerance * Math.max(1, magnitude[k] ?? 0));

    expect(again?.styles.length).toBe(tile?.styles.length);
    expect(patterns).toEqual(c.patterns);
    expect(sums.map((s) => [s.sublayer, s.features])).toEqual(c.sublayers.map((s) => [s.sublayer, s.features]));
    sums.forEach((s, i) => {
      const e = c.sublayers[i];

      if (!e) return;
      expect({
        sublayer: s.sublayer,
        sum: far(s.sum, e.sum, e.magnitude),
        weighted: far(s.weighted, e.weighted, e.magnitude),
      }).toEqual({
        sublayer: s.sublayer,
        sum: false,
        weighted: false,
      });
    });
  });
});
