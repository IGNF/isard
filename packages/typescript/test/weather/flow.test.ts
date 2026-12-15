/** The flow layer's page side: what it sends the engine (its fields read at their times there: `fields::layer`) */
import { describe, expect, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

describe('flow layers', () => {
  test('the fields, the time, the playing and the style sent; a still layer stops', async () => {
    const { map, engine } = await create();
    const field = { width: 2, height: 2, u: [1, 2, 3, 4], v: [0, 0, 0, 0], bounds: [2, 48, 3, 49] as const };
    const fields = [{ time: 10, field: { ...field, bounds: [...field.bounds] as [number, number, number, number] } }];
    const wind = map.addFlow({ fields, time: 15, particles: 5000, width: 2 });

    expect(engine.last('addFlow')).toEqual([5000, undefined]);
    expect(engine.last('setFlowFields')?.[1]).toBe(fields);
    expect(engine.last('setFlowTime')?.[1]).toBe(15);
    expect(engine.last('setFlowPlaying')?.[1]).toBe(true);
    expect(engine.last('setFlowStyle')?.[1]).toMatchObject({ width: 2 });

    wind.setPlaying(false);
    expect(engine.last('setFlowPlaying')?.[1]).toBe(false);
    expect(wind.getPlaying()).toBe(false);
  });
});
