import { describe, expect, test } from 'bun:test';
import { splatsTileset } from '../../src/layers/splats.ts';

/** The tileset of a `data:` URL */
const tileset = (url: string) => JSON.parse(decodeURIComponent(url.slice('data:application/json,'.length)));

describe('addSplats', () => {
  test('one tile, the file its content, placed east, north and up at its position', () => {
    const { asset, root } = tileset(splatsTileset({ url: 'https://example.org/scene.sog', position: [0, 0, 10] }));

    expect(asset.gltfUpAxis).toBe('Y');
    expect(root.content.uri).toBe('https://example.org/scene.sog');
    // At 0°, 0°: east along y, north along z, up along x, 10 m over the ellipsoid
    const t: number[] = root.transform;

    expect(t.slice(0, 3).map((v) => Math.round(v) + 0)).toEqual([0, 1, 0]);
    expect(t.slice(4, 7).map((v) => Math.round(v) + 0)).toEqual([0, 0, 1]);
    expect(t.slice(8, 11).map((v) => Math.round(v) + 0)).toEqual([1, 0, 0]);
    expect(t[12]).toBeCloseTo(6_378_147, 3);
  });

  test('turned by its heading, scaled, y down turned over', () => {
    const { asset, root } = tileset(
      splatsTileset({ url: 'https://example.org/s.sog', position: [0, 0], heading: 90, scale: 2, up: '-y' }),
    );
    const t: number[] = root.transform;

    expect(asset.gltfUpAxis).toBe('Y');
    // x turned clockwise from the east: south (−z at 0°, 0°), two metres a unit
    expect(t.slice(0, 3).map((v) => Math.round(v) + 0)).toEqual([0, 0, -2]);
    // y and z turned over: −east, −up
    expect(t.slice(4, 7).map((v) => Math.round(v) + 0)).toEqual([0, -2, 0]);
    expect(t.slice(8, 11).map((v) => Math.round(v) + 0)).toEqual([-2, 0, 0]);
  });
});
