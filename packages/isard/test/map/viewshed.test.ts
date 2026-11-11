/** Viewsheds: the observers given to the engine as numbers, their colors, coverage altitude and volume; cleared without
 * any */
import { describe, expect, test } from 'bun:test';
import { FakeEngine } from '../fakes.ts';
import { mapHarness } from '../map-harness.ts';

const { create } = await mapHarness();

const engineOf = (engine: unknown): FakeEngine => {
  if (!(engine instanceof FakeEngine)) throw new Error('not the fake engine');

  return engine;
};

describe('viewsheds', () => {
  test('an observer all round: its numbers, the defaults, no coverage altitude', async () => {
    const { map, engine: recorded } = await create();
    const engine = engineOf(recorded);

    map.setViewshed({ position: [6, 45] });

    const [observers, , , opacity, , coverage] = engine.last('setViewshed') ?? [];

    expect(Array.from(observers as Float64Array)).toEqual([6, 45, 1.7, 1000, Number.NaN, 0, 0, 0]);
    expect(opacity).toBeCloseTo(0.7);
    // No altitude (NaN), no volume
    expect(Array.from(coverage as Float64Array)).toEqual([Number.NaN, 0]);
  });

  test("a radar's coverage: one way, its altitude given; cleared without observers", async () => {
    const { map, engine: recorded } = await create();
    const engine = engineOf(recorded);

    map.setViewshed({ position: [5.9, 45.1], height: 15, range: 40_000, direction: 90, tilt: 5, altitude: 2500 });

    const [observers, , , , , coverage] = engine.last('setViewshed') ?? [];

    expect(Array.from(observers as Float64Array)).toEqual([5.9, 45.1, 15, 40_000, 90, 5, 60, 40]);
    expect(Array.from(coverage as Float64Array)).toEqual([2500, 0]);

    // Its volume in space
    map.setViewshed({ position: [5.9, 45.1], height: 15, range: 40_000, volume: true });
    expect(Array.from((engine.last('setViewshed') ?? [])[5] as Float64Array)).toEqual([Number.NaN, 1]);

    map.setViewshed(undefined);
    expect(engine.last('clearViewshed')).toEqual([]);
  });
});
