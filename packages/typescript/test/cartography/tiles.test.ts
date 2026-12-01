import { describe, expect, test } from 'bun:test';
import { parseTileKey, tileKey, tilesAround, wrapColumn } from '../../src/cartography/vectortiles/tiles.ts';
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
});
