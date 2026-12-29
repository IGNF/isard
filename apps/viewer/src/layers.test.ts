/** The viewer's layers: what stays on the map when one cannot be read */
import { afterEach, expect, mock, test } from 'bun:test';
import type { GeoMap } from 'isard';
import { Layers } from './layers.ts';

const { fetch: download } = globalThis;

afterEach(() => {
  globalThis.fetch = download;
});

test('a PMTiles archive that cannot be read: its failure told, no layer left on the map', async () => {
  const addPmtiles = mock(async () => ({}));
  const map = { addPmtiles } as unknown as GeoMap;
  const failed = Promise.withResolvers<string>();
  const layers = new Layers(map, (message) => failed.resolve(message));

  globalThis.fetch = (async () => new Response(null, { status: 404 })) as unknown as typeof fetch;

  const entry = layers.add({ type: 'addPmtiles', id: 'a', url: 'https://tiles.test/none.pmtiles' });

  expect(await failed.promise).toBeTruthy();
  expect(entry.error).toBeDefined();
  expect(entry.handles).toEqual([]);
  expect(addPmtiles).not.toHaveBeenCalled();
});
