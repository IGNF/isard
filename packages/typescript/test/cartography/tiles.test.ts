import { describe, expect, test } from 'bun:test';
import {
  nested,
  parseTileKey,
  replaced,
  tileKey,
  tilesAround,
  wrapColumn,
} from '../../src/cartography/vectortiles/tiles.ts';
import type { GeoMap } from '../../src/map.ts';
import type { Camera } from '../../src/wasm/isard_webgpu.js';

/** A map that only knows its bounds, and a camera at a center */
const view = (bounds: [number, number, number, number], center: [number, number], zoom: number) => ({
  map: { getBounds: () => bounds } as unknown as GeoMap,
  camera: { center, zoom } as unknown as Camera,
});

describe('tiles around the view', () => {
  test('keys go and come back', () => {
    expect(parseTileKey(tileKey(14, 8300, 5600))).toEqual([14, 8300, 5600]);
    expect(wrapColumn(-1, 3)).toBe(7);
    expect(wrapColumn(8, 3)).toBe(0);
  });

  test('the nearest to the center first, within the bounds', () => {
    const { map, camera } = view([2.3, 48.84, 2.4, 48.88], [2.35, 48.86], 14);
    const tiles = tilesAround(map, camera, 14, 9);

    expect(tiles.length).toBe(9);
    // The center's tile first
    expect(tiles[0]).toEqual([8298, 5636]);
    expect(new Set(tiles.map((t) => t.join('/'))).size).toBe(9);
  });

  test('across the antimeridian, the tiles of both sides', () => {
    // On the globe, a view across 180° has bounds that span the whole world
    const { map, camera } = view([-180, -17, 180, -16], [179.99, -16.5], 12);
    const columns = new Set(tilesAround(map, camera, 12, 36).map(([x]) => x));

    // The last columns of the world and its first ones
    expect(columns.has(4095)).toBe(true);
    expect(columns.has(0)).toBe(true);
    expect([...columns].every((x) => x >= 0 && x < 4096)).toBe(true);
  });

  test("a tile of an earlier view goes once the view's tiles over its ground are drawn, its ancestor or its descendants", () => {
    expect(nested([14, 8000, 5000], [16, 32003, 20001])).toBe(true);
    expect(nested([16, 32003, 20001], [14, 8000, 5000])).toBe(true);
    expect(nested([14, 8001, 5000], [16, 32003, 20001])).toBe(false);

    // Zoomed in: the old tile at 14, the view's four at 15 over it, two drawn
    const view: [number, number, number][] = [
      [15, 16000, 10000],
      [15, 16001, 10000],
      [15, 16000, 10001],
      [15, 16001, 10001],
    ];
    const drawn = new Set(['15/16000/10000', '15/16001/10000']);

    expect(replaced([14, 8000, 5000], view, drawn)).toBe(false);
    drawn.add('15/16000/10001');
    drawn.add('15/16001/10001');
    expect(replaced([14, 8000, 5000], view, drawn)).toBe(true);
    // Zoomed out: the old tile at 16 goes once its ancestor at 15 is drawn
    expect(replaced([16, 32001, 20001], [[15, 16000, 10000]], new Set())).toBe(false);
    expect(replaced([16, 32001, 20001], [[15, 16000, 10000]], new Set(['15/16000/10000']))).toBe(true);
    // Out of the view: nothing over its ground to wait for
    expect(replaced([14, 9000, 5000], view, drawn)).toBe(true);
  });
});
