/** The sprites of a vector basemap's style, loaded by the engine's module (the real one) and given to the map's
 * engine */
import { afterAll, expect, spyOn, test } from 'bun:test';
import { type FakeEngine, setGlobals } from '../../shared/fakes.ts';
import { mapHarness } from '../../shared/map-harness.ts';

const { create, loseDevice, restoreDevice } = await mapHarness();
const { VectorTiles } = await import('../../../src/cartography/vectortiles.ts');

const INDEX = { bus: { x: 0, y: 0, width: 1, height: 1 } };
const STYLE = {
  version: 8,
  sources: { planet: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}.pbf'] } },
  sprite: 'https://s/sprite',
  layers: [{ id: 'stops', type: 'symbol', source: 'planet', layout: { 'icon-image': 'bus' } }],
};

/** Whether the server answers, and the sprites it fails to give */
const server = { up: true, failing: [] as string[] };
const restore = setGlobals({
  devicePixelRatio: 1,
  createImageBitmap: async () => ({ width: 1, height: 1, close: () => undefined }),
  OffscreenCanvas: class {
    getContext() {
      return {
        drawImage: () => undefined,
        getImageData: () => ({ width: 1, height: 1, data: new Uint8ClampedArray(4) }),
      };
    }
  },
});
afterAll(restore);

/** Answers the sprite's files, and lets them load */
const settled = async (): Promise<void> => {
  const restoreFetch = setGlobals({
    fetch: async (url: unknown) =>
      server.up && !server.failing.some((sprite) => String(url).startsWith(sprite))
        ? new Response(JSON.stringify(INDEX))
        : new Response('', { status: 500 }),
  });

  await new Promise((resolve) => setTimeout(resolve, 20));
  restoreFetch();
};

/** The sprites of the labels' style last sent to an engine */
const labelledWith = (engine: FakeEngine): string[] => {
  const labels = engine.last('setVectorTileLabelStyle')?.[1] ?? engine.last('setVectorTileLayer')?.[6];

  return JSON.parse(String(labels)).sprites.map(({ id }: { id: string }) => id);
};

test('given to the engine once loaded, before the labels that name them, and again to the engine after a GPU loss', async () => {
  const { map, engine } = await create();
  const tiles = new VectorTiles(map, { style: STYLE });

  tiles.labels();
  await settled();
  expect(engine.args('addSprites').length).toBe(1);
  expect(labelledWith(engine)).toEqual(['default']);

  const given = engine.last('addSprites');

  await loseDevice(map);
  await restoreDevice();

  const next = map.engine as unknown as FakeEngine;

  expect(next).not.toBe(engine);
  expect(next.last('addSprites')).toEqual(given);
  tiles.remove();
  expect(next.last('removeSprites')).toEqual([given?.[0]]);
});

test('those that fail said once, asked for again by the next layer and then given to the engine', async () => {
  const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
  const { map, engine } = await create();
  const tiles = new VectorTiles(map, { style: STYLE });

  server.up = false;
  tiles.labels();
  await settled();
  expect(warn.mock.calls.map(String)).toEqual([
    "isard: 1 of the style's sprites not loaded, its icons and patterns missing",
  ]);
  warn.mockRestore();
  expect(labelledWith(engine)).toEqual([]);

  server.up = true;
  tiles.labels();
  await settled();
  expect(engine.args('addSprites').length).toBe(2);
  expect(labelledWith(engine)).toEqual(['default']);
});

test('one loaded stays when it fails as the others are asked for again', async () => {
  const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
  const { map, engine } = await create();
  const sprite = [
    { id: 'default', url: 'https://s/sprite' },
    { id: 'roads', url: 'https://s/roads' },
  ];
  const tiles = new VectorTiles(map, { style: { ...STYLE, sprite } });

  server.failing = ['https://s/roads'];
  tiles.labels();
  await settled();
  expect(labelledWith(engine)).toEqual(['default']);

  server.failing = ['https://s/sprite'];
  tiles.labels();
  await settled();
  server.failing = [];
  expect(labelledWith(engine).sort()).toEqual(['default', 'roads']);
  // None is missing any more: said the first time alone
  expect(warn).toHaveBeenCalledTimes(1);
  warn.mockRestore();
});

test('the tiles removed while they load: never given, nothing fails', async () => {
  const { map, engine } = await create();
  const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
  const answers: (() => void)[] = [];
  const restoreFetch = setGlobals({
    // The workers' module is fetched too
    fetch: async (url: unknown) =>
      String(url).startsWith(STYLE.sprite)
        ? new Promise((resolve) => {
            answers.push(() => resolve(new Response(JSON.stringify(INDEX))));
          })
        : new Response('', { status: 404 }),
  });
  const tiles = new VectorTiles(map, { style: STYLE });

  tiles.vectors();
  tiles.labels();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(answers.length).toBe(2);
  tiles.remove();
  answers.forEach((answer) => {
    answer();
  });
  await new Promise((resolve) => setTimeout(resolve, 20));
  restoreFetch();
  expect(engine.args('addSprites')).toEqual([]);
  expect(warn).not.toHaveBeenCalled();
  warn.mockRestore();
});
