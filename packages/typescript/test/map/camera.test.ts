/** The camera: fitting a box, merging, bounds, eased and flown moves handed to the engine (their trajectories are the
 * navigation's, tested in crates/domain/map/tests/flights.rs) */
import { describe, expect, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

describe('camera', () => {
  test('fitBounds: the engine frames the box (its altitudes, the padding by side); a jump, an ease or a flight', async () => {
    const { map, engine } = await create();

    map.setCamera({ center: [0, 0], zoom: 3, pitch: 40, bearing: 10 });
    map.fitBounds({ bounds: [2, 48, 3, 49], bottom: -10, top: 25 }, { padding: { top: 100 }, duration: 0 });
    expect(engine.last('fitCamera')).toEqual([
      Float64Array.of(2, 48, 3, 49),
      -10,
      25,
      Float64Array.of(100, 0, 0, 0),
      40,
      10,
      Number.POSITIVE_INFINITY,
    ]);
    expect(map.getCamera()).toMatchObject({ center: [2.5, 48.5], zoom: 15, pitch: 40, bearing: 10 });

    // A ground box, at another pitch, no closer than maxZoom, eased to
    map.fitBounds([4, 44, 5, 45], { pitch: 0, maxZoom: 12, duration: 100 });
    expect(engine.last('fitCamera')?.slice(1, 4)).toEqual([0, 0, Float64Array.of(40, 40, 40, 40)]);
    expect(engine.last('easeTo')).toEqual([Float64Array.of(4.5, 44.5, 12, 0, 10), 100, undefined]);

    // Flown to
    map.fitBounds([4, 44, 5, 45], { fly: true, speed: 2 });
    expect(engine.last('flyTo')?.slice(2, 4)).toEqual([1.42, 2]);

    expect(() => map.fitBounds([5, 44, 4, 45])).toThrow('fitBounds needs a box');
  });

  test('setCamera merges a partial camera', async () => {
    const { map } = await create({ center: [1, 2], zoom: 3, pitch: 10, bearing: 20 });

    map.setCamera({ zoom: 6 });
    expect(map.getCamera()).toEqual({ center: [1, 2], zoom: 6, pitch: 10, bearing: 20 });
  });

  test('getBounds: the engine bounds, the whole world if it gives none', async () => {
    const { map, engine } = await create();

    expect(map.getBounds()).toEqual([1, 2, 3, 4]);
    engine.boundsValue = new Float64Array(0);
    expect(map.getBounds()).toEqual([-180, -85, 180, 85]);
  });

  test('easeTo hands the engine the camera merged, its duration and an easing of its own sampled', async () => {
    const { map, engine } = await create({ bearing: 350 });

    map.easeTo({ bearing: 10, zoom: 15 }, 100);
    expect(engine.last('easeTo')).toEqual([Float64Array.of(2.4246, 48.8457, 15, 0, 10), 100, undefined]);

    map.easeTo({ zoom: 7 }, { duration: 300, easing: (t) => t * t });

    const [, duration, easing] = engine.last('easeTo') ?? [];

    expect(duration).toBe(300);
    expect(easing).toBeInstanceOf(Float64Array);
    expect([...(easing as Float64Array)].filter((_, i) => i % 32 === 0)).toEqual([0, 0.0625, 0.25, 0.5625, 1]);
  });

  test('flyTo hands the engine the camera merged, the canvas size, curve, speed and duration', async () => {
    const { map, engine } = await create({ center: [2, 48], zoom: 12 });

    map.flyTo({ center: [-74, 40.7], pitch: 40 }, { duration: 1000, curve: 2 });

    const [camera, viewport, ...rest] = engine.last('flyTo') ?? [];

    expect(camera).toEqual(Float64Array.of(-74, 40.7, 12, 40, 0));
    expect(typeof viewport).toBe('number');
    expect(rest).toEqual([2, 1.2, 1000, undefined]);
  });
});
