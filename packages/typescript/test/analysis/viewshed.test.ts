/** Viewsheds: the observers given to the engine as the page gave them (the engine reads and checks them:
 * `isard-analysis`'s `Settings::from_json` and its tests), undefined taking the viewshed off; what the engine refuses
 * is thrown to the page */
import { describe, expect, test } from 'bun:test';
import type { ViewshedOptions } from '../../src/types.ts';
import { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

const engineOf = (engine: unknown): FakeEngine => {
  if (!(engine instanceof FakeEngine)) throw new Error('not the fake engine');

  return engine;
};

describe('viewsheds', () => {
  test('one observer, several, none: given to the engine as they are', async () => {
    const { map, engine: recorded } = await create();
    const engine = engineOf(recorded);
    const radar: ViewshedOptions = { position: [5.9, 45.1], height: 15, range: 40_000, direction: 90, altitude: 2500 };

    map.setViewshed(radar);
    expect(engine.last('setViewshed')).toEqual([radar]);

    map.setViewshed([{ position: [6, 45] }, { position: [6.1, 45.1], range: 500 }]);
    expect(engine.last('setViewshed')).toEqual([[{ position: [6, 45] }, { position: [6.1, 45.1], range: 500 }]]);

    map.setViewshed(undefined);
    expect(engine.last('setViewshed')).toEqual([undefined]);
  });

  test('observers the engine refuses: its error thrown to the page', async () => {
    const { map, engine: recorded } = await create();
    const engine = engineOf(recorded);

    Object.assign(engine, {
      setViewshed: () => {
        throw new Error("isard: setViewshed's observer needs its position as [longitude, latitude] in degrees");
      },
    });

    expect(() => map.setViewshed({ center: [2.4358, 48.8427] } as never)).toThrow(/\[longitude, latitude\]/);
  });
});
