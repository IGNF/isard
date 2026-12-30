import { expect, test } from 'bun:test';
import { evaluate, Invoker, plain } from './invoke.ts';

const call = (method: string) => ({ target: 'map', method, args: [] });

test('a call on what `whenIdle` gives waits for the map to be idle', async () => {
  let rest = () => {};
  const idle = new Promise<void>((resolve) => {
    rest = resolve;
  });
  const order: string[] = [];
  const invoker = new Invoker({ whenIdle: () => idle, flyTo: () => order.push('flyTo') }, () => {});

  void invoker.run({ ...call('whenIdle'), handle: 'h1' });

  const value = invoker
    .run({ target: 'h1', method: '', args: [], access: 'value' })
    .then((given) => order.push(`idle, ${given}`));

  await invoker.run(call('flyTo'));
  rest();
  await value;
  expect(order).toEqual(['flyTo', 'idle, null']);
});

test('a call waits for what the one before it loads, not for the map to be idle', async () => {
  const made: string[] = [];
  let loaded = () => {};
  const grids = new Promise<void>((resolve) => {
    loaded = resolve;
  });
  const map = {
    // Never answered: a video plays
    whenIdle: () => new Promise(() => {}),
    readGrids: () => grids,
    flyTo: () => made.push('flyTo'),
    setTime: () => made.push('setTime'),
  };
  const invoker = new Invoker(map, () => {});

  void invoker.run(call('whenIdle'));
  await invoker.run(call('flyTo'));
  expect(made).toEqual(['flyTo']);

  const calls = [invoker.run(call('readGrids')), invoker.run(call('setTime'))];

  await Bun.sleep(1);
  expect(made).toEqual(['flyTo']);
  loaded();
  await Promise.all(calls);
  expect(made).toEqual(['flyTo', 'setTime']);
});

test('an export that does not exist is an error that names it, not an option left out', async () => {
  const invoker = new Invoker({}, () => {});

  await expect(invoker.resolve({ roofs: { $isard: 'isStret' } })).rejects.toThrow('isard: no export isStret');
  // An entry point without the name of one of its exports
  await expect(invoker.resolve({ $isard: 'isard/formats' })).rejects.toThrow('isard: no export isard/formats');
  expect(await invoker.resolve({ $isard: 'isStreet' })).toBeFunction();
});

test('a geometry deep in an answer keeps its positions', () => {
  const polygons = {
    type: 'MultiPolygon',
    coordinates: [
      [
        [
          [2, 48],
          [3, 48],
          [3, 49],
          [2, 48],
        ],
      ],
    ],
  };
  const features = [{ type: 'Feature', geometry: { type: 'GeometryCollection', geometries: [polygons] } }];
  const answer = { hits: [{ type: 'FeatureCollection', features }] };

  expect(plain(answer)).toEqual(answer);
});

test('an answer that contains itself is an error, unless the app does not ask for it', async () => {
  const loop: Record<string, unknown> = {};

  loop.self = loop;

  const invoker = new Invoker({ loop: () => loop }, () => {});

  await expect(invoker.run(call('loop'))).rejects.toThrow('isard: an answer nested more than');
  expect(await invoker.run({ ...call('loop'), answer: false })).toBeUndefined();
});

test("a widget is made by its name, as a class of isard's, and found by an app's own JavaScript", async () => {
  const invoker = new Invoker({}, () => {});
  const made = (method: string) => invoker.run({ target: 'module:isard', method, args: [], construct: true });

  await Promise.all(['NavigationControl', 'ScaleControl', 'TimeControl', 'AttributionControl'].map(made));
  expect(evaluate('typeof isard.Marker + typeof isard.GeoMap', {})).toBe('functionfunction');
});
