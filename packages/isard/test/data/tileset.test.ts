/** A 3D Tiles tileset's coverage: its children's boxes in longitude and latitude, a child tileset read when met */
import { afterEach, expect, test } from 'bun:test';
import { ecefLonLat, tilesetCoverage, volumeLonLat } from '../../src/data/tileset.ts';

const realFetch = globalThis.fetch;

afterEach(() => {
  globalThis.fetch = realFetch;
});

test('ECEF to longitude and latitude on WGS 84: the Panthéon', () => {
  // 2.3463° E, 48.8462° N, 60 m above the ellipsoid
  const [lon, lat] = ecefLonLat([4201842.2, 172164.5, 4779365.5]);

  expect(lon).toBeCloseTo(2.3463, 3);
  expect(lat).toBeCloseTo(48.8462, 3);
});

test('a region in radians and a box by its corners as longitude and latitude boxes', () => {
  const r = Math.PI / 180;

  expect(volumeLonLat({ region: [2 * r, 48 * r, 3 * r, 49 * r, 0, 100] })).toEqual([2, 48, 3, 49]);

  // A box of 1 km around a point of Paris: a hundredth of a degree or so each way
  const [w = 0, s = 0, e = 0, n = 0] =
    volumeLonLat({ box: [4201842.2, 172164.5, 4779365.5, 500, 0, 0, 0, 500, 0, 0, 0, 500] }) ?? [];

  expect(w).toBeLessThan(2.3463);
  expect(e).toBeGreaterThan(2.3463);
  expect(s).toBeLessThan(48.8462);
  expect(n).toBeGreaterThan(48.8462);
  expect(e - w).toBeLessThan(0.05);
  expect(volumeLonLat({ nothing: true })).toBeUndefined();
});

test('the boxes meeting a box: a child tileset read once, when met, its own children then', async () => {
  const r = Math.PI / 180;
  const asked: string[] = [];

  globalThis.fetch = (async (url: string) => {
    asked.push(url);

    return Response.json(
      url.endsWith('/nord/tileset.json')
        ? { root: { children: [{ boundingVolume: { region: [3 * r, 50.5 * r, 3.2 * r, 50.7 * r, 0, 1] } }] } }
        : {
            root: {
              children: [
                {
                  boundingVolume: { region: [1.5 * r, 49.6 * r, 4.5 * r, 51.6 * r, 0, 1] },
                  content: { uri: 'nord/tileset.json' },
                },
                { boundingVolume: { region: [2 * r, 48 * r, 3 * r, 49 * r, 0, 1] }, content: { uri: 'paris.glb' } },
              ],
            },
          },
    );
  }) as unknown as typeof fetch;

  const coverage = tilesetCoverage('https://b3d.example/tileset.json');

  // Paris: its box, no child tileset read
  expect(await coverage.within([2.3, 48.8, 2.4, 48.9])).toEqual([2, 48, 3, 49]);
  expect(asked).toEqual(['https://b3d.example/tileset.json']);
  // Brussels: in the Nord's first box, in none of its own
  expect(await coverage.within([4.3, 50.8, 4.4, 50.9])).toEqual([]);
  // Lille: in one of them; the Nord's tileset read once
  expect(await coverage.within([3.05, 50.6, 3.1, 50.65])).toEqual([3, 50.5, 3.2, 50.7]);
  expect(asked).toEqual(['https://b3d.example/tileset.json', 'https://b3d.example/nord/tileset.json']);
});
