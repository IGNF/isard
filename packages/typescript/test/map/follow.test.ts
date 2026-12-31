/** A WFS followed, the page's half: what the engine is told of each tile's answer (its choice of tiles is Rust's,
 * `isard_layers::feature_layers::follow`) */
import { afterEach, describe, expect, mock, spyOn, test } from 'bun:test';
import type { Engine } from '../../src/generated/wasm/isard_webgpu.js';
import { type FollowedLayer, WfsFollow } from '../../src/map/follow.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { fetchMock, create } = await mapHarness();
const passthrough = fetchMock.getMockImplementation();
const settled = () => new Promise((resolve) => setTimeout(resolve, 10));

afterEach(() => {
  mock.restore();
  if (passthrough) fetchMock.mockImplementation(passthrough);
});

/** A follow whose engine asks for the tiles 7 and 8, each answered with `body`; what the engine was told and the
 * warnings, once both are */
const followed = async (
  body: string,
  { params, status = 200 }: { params?: Record<string, string>; status?: number } = {},
) => {
  const told: unknown[][] = [];
  const added: unknown[][] = [];
  const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
  const none = Uint32Array.of();
  const asks = [
    { load: Uint32Array.of(7, 8), urls: ['https://wfs.test/7', 'https://wfs.test/8'], cancel: none, unload: none },
  ];
  const engine = {
    addFollow: (...args: unknown[]) => {
      added.push(args);

      return 1;
    },
    updateFollow: () => ({ ...(asks.shift() ?? { load: none, urls: [], cancel: none, unload: none }), free() {} }),
    followArrived: (...args: unknown[]) => {
      told.push(['arrived', ...args]);

      return true;
    },
    followFailed: (...args: unknown[]) => {
      told.push(['failed', ...args]);

      // The first failure alone is to be told (`isard_map::map::failures::LayerFailures`)
      return args[1] === 7;
    },
    removeFollow: () => undefined,
  };

  fetchMock.mockImplementation(async () => new Response(body, { status }));

  const layer = { geometryKind: 'points' } as unknown as FollowedLayer;
  const follow = new WfsFollow(
    {
      onViewChange: () => () => undefined,
      forget: () => undefined,
      failed: (error, _what, say) => say?.(error as Error),
    },
    layer,
    {
      typeName: 'BDTOPO_V3:batiment',
      ...(params ? { params } : {}),
    },
  );

  follow.attach(engine as unknown as Engine);
  await settled();

  const { pending } = follow;

  follow.stop();

  return { told, added, pending, warnings: warn.mock.calls.map((said) => String(said[0])) };
};

test('an answer that is not features (a server error page) is told to the engine as a failure, said when it answers so', async () => {
  const { told, pending, warnings } = await followed('<ExceptionReport>too many requests</ExceptionReport>');

  expect(told).toEqual([
    ['failed', 1, 7, 200],
    ['failed', 1, 8, 200],
  ]);
  expect(pending).toBe(0);
  expect(warnings).toEqual(['isard: BDTOPO_V3:batiment: a tile could not be read']);
});

test("a server's refusal is told to the engine with its status, which says whether to ask again", async () => {
  const { told } = await followed('<ExceptionReport>unknown type name</ExceptionReport>', { status: 400 });

  expect(told).toEqual([
    ['failed', 1, 7, 400],
    ['failed', 1, 8, 400],
  ]);
});

test('features are told to the engine as an answer', async () => {
  const { told, warnings } = await followed('{"type":"FeatureCollection","features":[]}');

  expect(told).toEqual([
    ['arrived', 1, 7],
    ['arrived', 1, 8],
  ]);
  expect(warnings).toEqual([]);
});

test('a parameter left undefined is not sent, the others as text', async () => {
  const params = { CQL_FILTER: 'hauteur > 10', startIndex: 0, sortBy: undefined } as unknown as Record<string, string>;
  const { added } = await followed('{"type":"FeatureCollection","features":[]}', { params });

  expect(added[0]?.[4]).toEqual(['CQL_FILTER', 'hauteur > 10', 'startIndex', '0']);
});

describe('map.followWfs', () => {
  const none = Uint32Array.of();
  /** What the engine asks of the page: tiles by their node, those to cancel, those to let go */
  const asked = ({
    load = [],
    cancel = [],
    unload = [],
  }: {
    load?: number[];
    cancel?: number[];
    unload?: number[];
  }) => ({
    load: load.length ? Uint32Array.from(load) : none,
    urls: load.map((node) => `https://wfs.test/${node}`),
    cancel: Uint32Array.from(cancel),
    unload: Uint32Array.from(unload),
    free() {},
  });
  const tree = (id: string, lon: number) => ({
    type: 'Feature',
    id,
    geometry: { type: 'Point', coordinates: [lon, 48] },
    properties: { name: id },
  });

  /** A map following a WFS into circles, its engine asking for `asks` in turn, one at each change of the view, and
   * showing `shown`; each tile answered with its trees */
  const following = async (tiles: Record<number, object[]>, asks: ReturnType<typeof asked>[]) => {
    const { map, engine } = await create();
    const state = { shown: Uint32Array.of() as Uint32Array | undefined };
    const told: unknown[][] = [];
    const removed: number[] = [];
    const signals = new Map<string, AbortSignal | null | undefined>();

    Object.assign(engine, {
      addFollow: () => 1,
      updateFollow: () => asks.shift() ?? asked({}),
      followShown: () => state.shown,
      followArrived: (...args: unknown[]) => {
        told.push(['arrived', ...args]);

        return true;
      },
      removeFollow: (id: number) => removed.push(id),
    });
    fetchMock.mockImplementation(async (url: unknown, init?: RequestInit) => {
      signals.set(String(url), init?.signal);

      const features = tiles[Number(String(url).split('/').at(-1))];

      // A tile without an answer: pending until its request is aborted
      if (!features) return new Promise((_, reject) => init?.signal?.addEventListener('abort', reject));

      return Response.json({ type: 'FeatureCollection', features });
    });

    const layer = map.addCircles({ data: { type: 'FeatureCollection', features: [] } });
    const follow = map.followWfs(layer, { typeName: 'test:trees' });
    const names = () => layer.features().map(({ properties }) => (properties as { name?: string }).name);

    return { map, layer, follow, state, told, removed, signals, names };
  };

  /** Once `done`, or after a second: the features of the tiles are gathered for 150 ms before the layer has them */
  const until = async (done: () => boolean) => {
    for (let i = 0; i < 100 && !done(); i += 1) await settled();
  };

  test('the layer holds the features of the tiles shown, one in two tiles once', async () => {
    const { state, names, told } = await following(
      { 7: [tree('ash', 2), tree('elm', 2.1)], 8: [tree('elm', 2.1), tree('oak', 2.2)] },
      [asked({ load: [7, 8] })],
    );

    state.shown = Uint32Array.of(7, 8);
    await until(() => names().length > 0);
    expect(names()).toEqual(['ash', 'elm', 'oak']);
    expect(told).toEqual([
      ['arrived', 1, 7],
      ['arrived', 1, 8],
    ]);
  });

  test('the view moved: the tiles let go leave the layer, a tile left before its answer is cancelled', async () => {
    const { map, follow, state, names, signals } = await following({ 7: [tree('ash', 2)], 8: [tree('oak', 2.2)] }, [
      asked({ load: [7, 9] }),
      asked({}),
      asked({ load: [8], cancel: [9], unload: [7] }),
    ]);

    state.shown = Uint32Array.of(7);
    await until(() => names().length > 0);
    expect(names()).toEqual(['ash']);
    expect(follow.pending).toBe(1);
    expect(signals.get('https://wfs.test/9')?.aborted).toBe(false);

    state.shown = Uint32Array.of(8);
    map.emit('moveend', map.getCamera());
    expect(signals.get('https://wfs.test/9')?.aborted).toBe(true);
    await until(() => names()[0] === 'oak');
    expect(names()).toEqual(['oak']);
    expect(follow.pending).toBe(0);
  });

  test('stopped, or its layer removed: its requests cancelled, the engine told once, nothing asked any more', async () => {
    for (const stop of ['stop', 'layer'] as const) {
      const asks = [asked({ load: [9] }), asked({ load: [10] })];
      const { map, layer, follow, removed, signals } = await following({}, asks);

      await settled();
      if (stop === 'stop') follow.stop();
      else layer.remove();
      expect(signals.get('https://wfs.test/9')?.aborted).toBe(true);
      expect(follow.pending).toBe(0);
      follow.stop();
      expect(removed).toEqual([1]);
      map.emit('moveend', map.getCamera());
      await settled();
      expect([...signals.keys()]).toEqual(['https://wfs.test/9']);
    }
  });
});
