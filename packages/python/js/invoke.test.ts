import { expect, test } from 'bun:test';
import { Invoker } from './invoke.ts';

const call = (method: string) => ({ target: 'map', method, args: [] });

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
