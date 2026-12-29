/** A WFS followed, the page's half: what the engine is told of each tile's answer (its choice of tiles is Rust's,
 * `isard_layers::feature_layers::follow`) */
import { afterEach, expect, mock, spyOn, test } from 'bun:test';
import { type FollowedLayer, WfsFollow } from '../../src/map/follow.ts';
import type { Engine } from '../../src/wasm/isard_webgpu.js';
import { mapHarness } from '../shared/map-harness.ts';

const { fetchMock } = await mapHarness();
const passthrough = fetchMock.getMockImplementation();
const settled = () => new Promise((resolve) => setTimeout(resolve, 10));

afterEach(() => {
  mock.restore();
  if (passthrough) fetchMock.mockImplementation(passthrough);
});

/** A follow whose engine asks for the tiles 7 and 8, each answered with `body`; what the engine was told and the
 * warnings, once both are */
const followed = async (body: string, params?: Record<string, string>) => {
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
    followAnswered: (...args: unknown[]) => {
      told.push(args);

      return true;
    },
    removeFollow: () => undefined,
  };

  fetchMock.mockImplementation(async () => new Response(body));

  const layer = { geometryKind: 'points' } as unknown as FollowedLayer;
  const follow = new WfsFollow({ onViewChange: () => () => undefined, forget: () => undefined }, layer, {
    typeName: 'BDTOPO_V3:batiment',
    ...(params ? { params } : {}),
  });

  follow.attach(engine as unknown as Engine);
  await settled();

  const { pending } = follow;

  follow.stop();

  return { told, added, pending, warnings: warn.mock.calls.map((said) => String(said[0])) };
};

test('an answer that is not features (a server error page) is told to the engine as a failure, said once', async () => {
  const { told, pending, warnings } = await followed('<ExceptionReport>too many requests</ExceptionReport>');

  expect(told).toEqual([
    [1, 7, false],
    [1, 8, false],
  ]);
  expect(pending).toBe(0);
  expect(warnings).toEqual(['isard: BDTOPO_V3:batiment: a tile could not be read (its next failures not reported)']);
});

test('features are told to the engine as an answer', async () => {
  const { told, warnings } = await followed('{"type":"FeatureCollection","features":[]}');

  expect(told).toEqual([
    [1, 7, true],
    [1, 8, true],
  ]);
  expect(warnings).toEqual([]);
});

test('a parameter left undefined is not sent, the others as text', async () => {
  const params = { CQL_FILTER: 'hauteur > 10', startIndex: 0, sortBy: undefined } as unknown as Record<string, string>;
  const { added } = await followed('{"type":"FeatureCollection","features":[]}', params);

  expect(added[0]?.[4]).toEqual(['CQL_FILTER', 'hauteur > 10', 'startIndex', '0']);
});
