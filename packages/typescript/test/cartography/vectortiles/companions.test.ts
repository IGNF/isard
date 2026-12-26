/** The raster layers of a vector style shown as raster layers of the map, read by the engine already loaded */
import { expect, spyOn, test } from 'bun:test';
import { FakeStyleRasters } from '../../shared/fakes.ts';
import { mapHarness } from '../../shared/map-harness.ts';

const { create } = await mapHarness();
const { VectorTiles } = await import('../../../src/cartography/vectortiles.ts');

test("an operator isard does not know in a raster layer's opacity is warned about once, the layer shown", async () => {
  const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
  const { map } = await create();
  const added = spyOn(map, 'addRaster');
  const style = {
    version: 8,
    sources: {
      planet: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}.pbf'] },
      shade: { type: 'raster', tiles: ['https://t/{z}/{x}/{y}.png'], maxzoom: 6, tileSize: 256 },
    },
    layers: [{ id: 'relief', type: 'raster', source: 'shade' }],
  };
  const tiles = () => new VectorTiles(map, { style });

  FakeStyleRasters.unsupportedOperators = ['raster-only-operator'];
  tiles().vectors();
  tiles().vectors();
  await new Promise((resolve) => setTimeout(resolve, 0));

  const reports = warn.mock.calls.filter(([said]) => String(said).includes('raster-only-operator'));

  FakeStyleRasters.unsupportedOperators = [];
  warn.mockRestore();
  expect(added.mock.calls[0]?.[0]).toMatchObject({
    url: 'https://t/{z}/{x}/{y}.png',
    size: 256,
    maxZoom: 6,
    opacity: 1,
  });
  expect(reports).toHaveLength(1);
});
