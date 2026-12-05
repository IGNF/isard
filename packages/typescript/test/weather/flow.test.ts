/** The flow layers: their field, style and steps */
import { describe, expect, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { frames, create } = await mapHarness();

describe('flow layers', () => {
  test('the field and the style sent; a step each animation frame while it plays, none paused', async () => {
    const { map, engine } = await create();
    const field = {
      width: 2,
      height: 2,
      u: [1, 2, 3, 4],
      v: [0, 0, 0, 0],
      bounds: [2, 48, 3, 49] as [number, number, number, number],
    };
    const wind = map.addFlow({
      field,
      particles: 5000,
      colors: [
        [0, '#000000'],
        [10, '#ffffff'],
      ],
    });
    const [, width, height, u, , bounds] = engine.last('setFlowField') ?? [];
    const [, speeds, colors] = engine.last('setFlowStyle') ?? [];
    const numbers = (a: unknown) => [...(a as Iterable<number>)];

    expect(engine.last('addFlow')).toEqual([5000, 24]);
    expect([width, height, numbers(u), numbers(bounds)]).toEqual([2, 2, [1, 2, 3, 4], [2, 48, 3, 49]]);
    expect(numbers(speeds)).toEqual([0, 10]);
    expect(numbers(colors)).toEqual([0, 0, 0, 1, 1, 1, 1, 1]);

    // A step each frame, by the time since the last
    const steps = engine.args('stepFlow').length;

    frames.run(1000);
    frames.run(1020);
    expect(engine.args('stepFlow').length).toBe(steps + 2);
    expect(engine.last('stepFlow')?.[1]).toBeCloseTo(0.02, 6);
    // Paused: none, but a step asked for
    wind.pause();
    frames.flush();
    expect(engine.args('stepFlow').length).toBe(steps + 2);
    wind.step(0.5);
    expect(engine.last('stepFlow')?.[1]).toBe(0.5);
    expect(wind.playing).toBe(false);
    wind.remove();
  });

  test("a model's hours: the two fields around the time sent, mixed by how far between them", async () => {
    const { map, engine } = await create();
    const hour = (u: number) => ({
      width: 2,
      height: 2,
      u: [u, u, u, u],
      v: [0, 0, 0, 0],
      bounds: [2, 48, 3, 49] as [number, number, number, number],
    });
    const wind = map.addFlow({
      fields: [
        { time: 3_600_000, field: hour(2) },
        { time: 0, field: hour(1) },
        { time: 7_200_000, field: hour(3) },
      ],
      time: 1_800_000,
      playing: false,
    });
    const first = (a: unknown[] | undefined, k = 3) => (a?.[k] as Float32Array | undefined)?.[0];
    const length = (a: unknown[] | undefined) => (a?.[1] as Float32Array | undefined)?.length;

    // Sorted by time: halfway between the first two
    expect(first(engine.last('setFlowField'))).toBe(1);
    expect(first(engine.last('setFlowNext'), 1)).toBe(2);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0.5);
    // Within the same two: only the blend
    const sent = engine.args('setFlowField').length;

    wind.setTime(2_700_000);
    expect(engine.args('setFlowField').length).toBe(sent);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0.75);
    // Between the next two: the next hour already on the engine becomes its field, only the one after it sent
    wind.setTime(new Date(5_400_000));
    expect(engine.args('setFlowField').length).toBe(sent);
    expect(engine.args('promoteFlowNext').length).toBe(1);
    expect(first(engine.last('setFlowNext'), 1)).toBe(3);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0.5);
    // Past the last: its field alone
    wind.setTime(9_000_000);
    expect(engine.args('promoteFlowNext').length).toBe(2);
    expect(length(engine.last('setFlowNext'))).toBe(0);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0);
    // Back among the hours, then before the first (its field alone), then in the first two again
    wind.setTime(1_800_000);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0.5);
    wind.setTime(-1_000);
    expect(length(engine.last('setFlowNext'))).toBe(0);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0);
    wind.setTime(900_000);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0.25);
    wind.remove();
  });
});
