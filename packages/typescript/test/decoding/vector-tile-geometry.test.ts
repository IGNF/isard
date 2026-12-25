import { afterAll, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { setTaskStyle, tileVectors } from '../../src/decoding/basemap/geometry.ts';
import { vectorTilesModule } from '../../src/decoding/basemap/module.ts';
import { vectorKind } from '../../src/style/vectorstyle.ts';
import initVectorTiles from '../../src/wasm/isard_vector_tiles.js';
import { unpacked } from '../shared/packed-tile.ts';
import { taskInput } from '../shared/vector-tile-task.ts';
import { type Fingerprint, fingerprint } from './vector-tile-geometry-fingerprint.ts';

/** The characterization (`tests/fixtures/vector-tile-geometry.json`, recorded on the former TypeScript cut at main
 * 228724bc) */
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
    /** Per array, its fingerprint (and the metres per Mercator unit and the corners, which the Rust test reads) */
    geometry: Record<string, Fingerprint>;
    mesh: Record<string, Fingerprint | boolean | number[]>;
  }[];
}

/**
 * The arrays allowed to differ a little in the case with generated roofs: the metres per Mercator unit the roofs are
 * built with now come from `isard-geodesy` (2π × 6,378,137 m) where the former cut wrote 40,075,016.686 m, a relative
 * 1.1e-11, and a few generated roofs fall the other side of a threshold. Compared by their length and sum within a
 * thousandth (`crates/domain/layers/tests/vector_tile_geometry.rs`)
 */
const STATED = ['blocks', 'blockIndices', 'blockRanges'];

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
    const layers = style.layers.filter((l) => vectorKind(l as never) !== undefined);
    // The style as the engine broadcasts it (`TaskStyle::to_json`)
    const broadcast = {
      tiles: `mem://${c.tile}/{z}/{x}/{y}`,
      maxzoom: fixture.sourceMaxZoom,
      roofs: c.roofs,
      layers,
    };

    setTaskStyle('k', 1, new TextEncoder().encode(JSON.stringify(broadcast)));
    // Prepared by the vector tiles module in one call, as the worker's `vectors` task does
    const prepared = await tileVectors({
      type: 'vectors',
      key: 'k',
      input: taskInput(1, c.at, { deepest: fixture.deepest, prism: c.prism }),
      covered: c.covered,
      id: 1,
    });

    expect(prepared).toBeDefined();
    if (!prepared) return;

    const tile = unpacked(prepared.packed);
    const { fills, circles, mesh } = tile;

    // What the engine is given: the polygons (picked and drawn over the relief), the circles, the features' sublayers
    // and styles, the mesh
    const geometry: Record<string, Fingerprint> = {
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
    };

    Object.entries(geometry).forEach(([key, value]) => {
      expect({ [key]: c.geometry[key] }).toEqual({ [key]: value });
    });
    const got: Record<string, Fingerprint | boolean | number[]> = {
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
      // Its extent; each sublayer's box after it (`TileMesh::fill_boxes`) is tested where it is made
      bounds: Array.from(mesh.bounds).slice(0, 4),
    };

    // The stated difference (the Rust test says it too): the generated roofs built with the geodesy's metres
    if (c.roofs === 'generated') {
      STATED.forEach((key) => {
        const [a, b] = [got[key] as Fingerprint, c.mesh[key] as Fingerprint];

        expect(Math.abs(a.length - b.length)).toBeLessThanOrEqual(1e-3 * b.length);
        expect(Math.abs(a.sum - b.sum)).toBeLessThanOrEqual(1e-3 * Math.abs(b.sum));
        got[key] = b;
      });
    }
    expect(got).toEqual(c.mesh);
  });
});
