import { afterAll, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { raisedLayers, tessellate, tileVectors } from '../../src/decoding/basemap/geometry.ts';
import { vectorTilesModule } from '../../src/decoding/basemap/module.ts';
import { renderers } from '../../src/decoding/basemap/tiles.ts';
import { vectorKind } from '../../src/style/vectorstyle.ts';
import initVectorTiles from '../../src/wasm/isard_vector_tiles.js';
import { type Fingerprint, fingerprint } from './vector-tile-geometry-fingerprint.ts';

/** The characterization (`tests/fixtures/vector-tile-geometry.json`, `scripts/test/vector-tile-geometry-fixture.ts`) */
interface Fixture {
  sourceMaxZoom: number;
  deepest: number;
  cases: {
    name: string;
    style: string;
    tile: string;
    source: number[];
    at: number[];
    roofs: string;
    covered: number[];
    prism: boolean;
    geometry: Record<string, Fingerprint | number | number[]>;
    mesh: Record<string, Fingerprint | boolean | number[]>;
  }[];
}

const root = join(import.meta.dir, '../../../..');
const fixture = JSON.parse(readFileSync(join(root, 'tests/fixtures/vector-tile-geometry.json'), 'utf8')) as Fixture;
const gunzipped = (file: string) => new Uint8Array(gunzipSync(readFileSync(join(root, file))));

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

describe('the geometry of a vector tile, characterized (tests/fixtures/vector-tile-geometry.json)', () => {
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

    renderers.set('k', renderer as never);
    const [z, x, y] = c.at;
    const work = { type: 'vectors', key: 'k', z, x, y, deepest: fixture.deepest, roofs: c.roofs, covered: c.covered };
    const tile = await tileVectors(renderer as never, { ...work, id: 1 } as never);
    const mesh = tile && tessellate(tile, raisedLayers(renderer as never), c.prism);

    expect(tile).toBeDefined();
    expect(mesh).toBeDefined();
    if (!tile || !mesh) return;

    const { fills, circles } = tile;

    // What the engine is given: the polygons (picked and drawn over the relief), the circles, the features' sublayers
    // and styles, the mesh
    expect({
      'fills.points': fingerprint(fills.points),
      'fills.ringStart': fingerprint(fills.ringStart),
      'fills.polygonStart': fingerprint(fills.polygonStart),
      'fills.feature': fingerprint(fills.feature),
      'fills.fillStart': fingerprint(fills.fillStart),
      'circles.points': fingerprint(circles?.points ?? new Float64Array()),
      'circles.feature': fingerprint(circles?.feature ?? new Uint32Array()),
      'circles.circleStart': fingerprint(circles?.circleStart ?? new Uint32Array()),
      sublayer: fingerprint(tile.sublayer),
      styles: fingerprint(tile.styles),
    }).toEqual({
      'fills.points': c.geometry['fills.points'],
      'fills.ringStart': c.geometry['fills.ringStart'],
      'fills.polygonStart': c.geometry['fills.polygonStart'],
      'fills.feature': c.geometry['fills.feature'],
      'fills.fillStart': c.geometry['fills.fillStart'],
      'circles.points': c.geometry['circles.points'],
      'circles.feature': c.geometry['circles.feature'],
      'circles.circleStart': c.geometry['circles.circleStart'],
      sublayer: c.geometry.sublayer,
      styles: c.geometry.styles,
    });
    expect({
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
    }).toEqual(c.mesh);
  });
});
