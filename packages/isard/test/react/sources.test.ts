/** The sources of the React components: told apart by their key, the same thing loaded the same key */
import { expect, test } from 'bun:test';
import { collada, geojson, gpx, source, wfs, windGrids } from '../../src/react/sources.ts';

test('a source written again at each render keeps its key; another URL, box or option another key', () => {
  expect(wfs('BDTOPO_V3:batiment', [2.4, 48.8, 2.5, 48.9]).$source).toBe(
    wfs('BDTOPO_V3:batiment', [2.4, 48.8, 2.5, 48.9]).$source,
  );
  expect(wfs('BDTOPO_V3:batiment', [2.4, 48.8, 2.5, 48.9]).$source).not.toBe(
    wfs('BDTOPO_V3:batiment', [2.4, 48.8, 2.5, 49]).$source,
  );
  expect(wfs('a', [0, 0, 1, 1], { srsName: 'EPSG:2154' }).$source).not.toBe(wfs('a', [0, 0, 1, 1]).$source);
  // The same URL, another kind of file: another thing loaded
  expect(new Set([geojson('x').$source, gpx('x').$source, collada('x').$source, windGrids('x').$source]).size).toBe(4);
  expect(source('mine', async () => 1).$source).toBe('mine');
});

test("the wind's grids need the map; the others load without it", async () => {
  expect(windGrids('w.grib2').map).toBe(true);
  expect(wfs('a', [0, 0, 1, 1]).map).toBeUndefined();
  await expect(windGrids('w.grib2').load(new AbortController().signal, undefined)).rejects.toThrow('no map');
  expect(await source('mine', async () => 42).load(new AbortController().signal, undefined)).toBe(42);
});
