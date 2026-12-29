/** A vector basemap's style loaded by the engine, read by the page */
import { expect, mock, spyOn, test } from 'bun:test';
import { loadVectorStyle } from '../../../src/cartography/vectortiles/style.ts';
import { loadFakeEngine } from '../../shared/loaded-engine.ts';

test("a style the page cannot read: rejected, the engine's copy of it freed", async () => {
  const free = mock(() => undefined);
  const read = () => ({ style: '[]', tiles: '', maxzoom: 0, rasters: [] });
  const load = spyOn(await loadFakeEngine(), 'loadVectorStyle').mockResolvedValue({ read, free } as never);
  const loading = loadVectorStyle('https://s/style.json', false);

  await expect(loading).rejects.toThrow('isard: the engine loaded a style that is not one');
  load.mockRestore();
  expect(free).toHaveBeenCalledTimes(1);
});
