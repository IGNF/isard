import { expect, test } from 'bun:test';
import { Invoker } from './invoke.ts';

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
