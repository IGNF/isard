/** Lines of sight: the ends given to the engine as numbers, its measure turned into a result, the lines drawn */
import { describe, expect, test } from 'bun:test';
import { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

const engineOf = (engine: unknown): FakeEngine => {
  if (!(engine instanceof FakeEngine)) throw new Error('not the fake engine');

  return engine;
};

describe('lines of sight', () => {
  test('measured once the engine has: the obstacle placed along the line, the line through the ends', async () => {
    const { map, engine: recorded } = await create();
    const engine = engineOf(recorded);

    engine.elevation = 100;

    const measured = map.lineOfSight({ from: [6, 45], to: [6.1, 45, 10] }, { timeout: 2000 });

    // A frame later: stopped at a quarter of the line, 1000 m long, its ends at 101.7 and 110 m
    await new Promise((resolve) => setTimeout(resolve, 60));
    engine.sight = Float64Array.of(0.25, 1000, 0, 101.7, 110);

    const result = await measured;

    expect(Array.from(engine.last('lineOfSight')?.[0] as Float64Array)).toEqual([6, 45, 1.7, 6.1, 45, 10]);
    expect(result.visible).toBe(false);
    expect(result.altitudes).toEqual([101.7, 110]);
    expect(result.obstacle?.lonLat[0]).toBeCloseTo(6.025);
    expect(result.obstacle?.distance).toBeCloseTo(250);
    // The line 101.7 + (110 - 101.7) / 4 there, the ground at 100
    expect(result.obstacle?.height).toBeCloseTo(3.775);
    expect(result.profile).toHaveLength(64);
    expect(result.profile.at(-1)?.line).toBeCloseTo(110);
  });

  test('seen: no obstacle; past its timeout, rejected', async () => {
    const { map, engine: recorded } = await create();
    const engine = engineOf(recorded);

    engine.sight = Float64Array.of(Number.POSITIVE_INFINITY, 500, 1, 2, 3);
    expect((await map.lineOfSight({ from: [6, 45], to: [6.01, 45] })).obstacle).toBeUndefined();
    engine.sight = undefined;
    await expect(map.lineOfSight({ from: [6, 45], to: [6.01, 45] }, { timeout: 0 })).rejects.toThrow('in time');
  });

  test('drawn: each line its ends, colors and width; none once removed', async () => {
    const { map, engine } = await create();
    const line = map.addLineOfSight({ from: [6, 45, 3], to: [6.1, 45], visibleColor: '#00ff00', width: 4 });
    const drawn = () => Array.from((engine.last('setSightLines')?.[0] as Float64Array | undefined) ?? []);

    expect(drawn().slice(0, 6)).toEqual([6, 45, 3, 6.1, 45, 0]);
    expect(drawn().slice(6, 9)).toEqual([0, 1, 0]);
    expect(drawn().at(-1)).toBe(4);
    line.setEnds({ from: [6, 45, 3], to: [6.2, 45] });
    expect(drawn()[3]).toBe(6.2);
    line.remove();
    expect(drawn()).toEqual([]);
  });
});
