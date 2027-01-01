/** A vector layer's style given to the engine, its raster layers shown as raster layers of the map */
import { describe, expect, spyOn, test } from 'bun:test';
import type { VectorsOptions } from '../../../src/generated/cartography/vectors.ts';
import { FakeStyleRasters } from '../../shared/fakes.ts';
import { mapHarness } from '../../shared/map-harness.ts';

const { create } = await mapHarness();
const { VectorTiles } = await import('../../../src/cartography/vectortiles.ts');
const { TaskPool } = await import('../../../src/decoding/task-pool.ts');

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

describe("a vector layer's style given to the engine, then its tiles streamed", () => {
  const STYLE = {
    version: 8,
    sources: { planet: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}.pbf'] } },
    layers: [{ id: 'water', type: 'fill', source: 'planet', 'source-layer': 'water' }],
  };
  const failing = (): boolean => {
    throw new Error("the application's function");
  };

  /** What is warned about and how many times the tiles are streamed, `options` applied then the quality changed */
  const applied = async (style: object, options: VectorsOptions) => {
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
    const { map, engine } = await create();
    const layer = new VectorTiles(map, { style: style as never }).vectors(options);
    const settled = () => new Promise((resolve) => setTimeout(resolve, 20));

    await settled();
    layer.qualityChanged();
    await settled();

    const warnings = warn.mock.calls.map((said) => said.map(String).join(' '));

    warn.mockRestore();

    return { warnings, streamed: engine.args('setVectorTileLoading').length };
  };

  test.each([['layers'], ['streets']] as const)('`%s` throws: said once, no tile streamed', async (option) => {
    expect(await applied(STYLE, { [option]: failing })).toEqual({
      warnings: ["isard: a vector layer's style Error: the application's function"],
      streamed: 0,
    });
  });

  test('the style does not load: said by its `VectorTiles` alone', async () => {
    const { warnings, streamed } = await applied({ version: 8, sources: {}, layers: [] }, {});

    expect(warnings).toHaveLength(1);
    expect(warnings[0]).toStartWith('isard: vector tiles');
    expect(streamed).toBe(0);
  });

  test('nothing fails: its tiles streamed, again when the quality changes', async () => {
    expect(await applied(STYLE, {})).toEqual({ warnings: [], streamed: 2 });
  });
});

test("the labels' `layers` throws: said once, again no more when the camera stops, no label shown", async () => {
  const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
  const { map, engine } = await create();
  const style = {
    version: 8,
    sources: { planet: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}.pbf'] } },
    layers: [{ id: 'towns', type: 'symbol', source: 'planet', 'source-layer': 'place' }],
  };
  const settled = () => new Promise((resolve) => setTimeout(resolve, 20));

  new VectorTiles(map, { style: style as never }).labels({
    layers: () => {
      throw new Error("the application's function");
    },
  });
  await settled();
  map.emit('moveend', map.getCamera());
  await settled();

  const warnings = warn.mock.calls.map((said) => said.map(String).join(' '));

  warn.mockRestore();
  expect(warnings).toEqual(["isard: a symbol layer's style Error: the application's function"]);
  expect(engine.args('setVectorTileLabelStyle')).toEqual([]);
  expect(engine.args('setVectorTileLayer')).toEqual([]);
});

/** A style of one line layer and one symbol layer */
const ROADS = {
  version: 8,
  sources: { planet: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}.pbf'] } },
  layers: [
    { id: 'roads', type: 'line', source: 'planet', 'source-layer': 'road' },
    { id: 'towns', type: 'symbol', source: 'planet', 'source-layer': 'place' },
  ],
};

test('labels removed before the style is loaded: no layer of tiles made for them after', async () => {
  const { map, engine } = await create();

  new VectorTiles(map, { style: ROADS as never }).labels().remove();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(engine.args('addVectorTiles')).toEqual([]);
  expect(engine.args('setVectorTileLabelStyle')).toEqual([]);
});

test('a layer removed: its style let go by the workers, once', async () => {
  const { map, engine } = await create();
  const forget = spyOn(TaskPool.prototype, 'forgetLayerState');
  const tiles = new VectorTiles(map, { style: ROADS as never });
  const [first] = [tiles.vectors(), tiles.vectors()];

  first?.remove();
  expect(forget.mock.calls.map(([task]) => task)).toEqual(['vectors']);
  expect(tiles.vectorLayers).toHaveLength(1);
  tiles.remove();
  expect(forget).toHaveBeenCalledTimes(2);
  expect(engine.args('removeLayer')).toHaveLength(2);
  forget.mockRestore();
});

test("a vector layer hidden hides its style's rasters and its 3D buildings, shown again with it", async () => {
  const { map, engine } = await create();
  const style = {
    version: 8,
    sources: {
      planet: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}.pbf'] },
      shade: { type: 'raster', tiles: ['https://t/{z}/{x}/{y}.png'], maxzoom: 6, tileSize: 256 },
    },
    layers: [{ id: 'relief', type: 'raster', source: 'shade' }],
  };
  const layer = new VectorTiles(map, { style: style as never }).vectors({
    buildings3d: { url: 'https://t/tileset.json' },
  });

  await new Promise((resolve) => setTimeout(resolve, 0));
  layer.setVisible(false);
  expect(engine.last('setRasterStyle')?.[1]).toBe(0);
  expect(engine.last('setTiles3dShown')?.[1]).toBe(false);
  // The camera moved while hidden: still hidden
  map.emit('move', map.getCamera());
  expect(engine.last('setRasterStyle')?.[1]).toBe(0);
  layer.setVisible(true);
  expect(engine.last('setRasterStyle')?.[1]).toBe(1);
  expect(engine.last('setTiles3dShown')?.[1]).toBe(true);
});
