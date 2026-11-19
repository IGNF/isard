/** The camera: fitting a box, merging, bounds, eased and flown moves, the easing */
import { describe, expect, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { frames, create } = await mapHarness();
const { defaultEasing } = await import('../../src/util/animation.ts');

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
    ]);
    expect(map.getCamera()).toMatchObject({ center: [2.5, 48.5], zoom: 15, pitch: 40, bearing: 10 });

    // A ground box, at another pitch, no closer than maxZoom, eased to
    map.fitBounds([4, 44, 5, 45], { pitch: 0, maxZoom: 12, duration: 100 });
    expect(engine.last('fitCamera')?.slice(1, 4)).toEqual([0, 0, Float64Array.of(40, 40, 40, 40)]);
    frames.flush(50, performance.now() + 1000);
    expect(map.getCamera()).toMatchObject({ center: [4.5, 44.5], zoom: 12, pitch: 0 });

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

  test('easeTo turns the short way and ends on the camera asked for', async () => {
    const { map, engine } = await create({ bearing: 350 });

    map.easeTo({ bearing: 10, zoom: 15 }, 100);
    expect(engine.last('preload')).toEqual([2.4246, 48.8457, 15, 0, 10]);

    const start = performance.now();

    frames.run(start + 50);

    const middle = map.getCamera();

    // From 350 through 0: past 350, not down through 180
    expect(middle.bearing > 350 || middle.bearing < 10).toBe(true);
    expect(middle.zoom).toBeGreaterThan(13);
    expect(middle.zoom).toBeLessThan(15);
    frames.flush(50, start + 1000);

    const end = map.getCamera();

    expect(end.zoom).toBe(15);
    expect(((end.bearing % 360) + 360) % 360).toBeCloseTo(10, 9);
    expect(engine.args('clearPreload').length).toBeGreaterThan(0);
  });

  test('easeTo with no duration jumps at the next frame', async () => {
    const { map } = await create();

    map.easeTo({ center: [10, 20] }, { duration: 0 });
    frames.run();
    expect(map.getCamera().center).toEqual([10, 20]);
  });

  test('a new animation replaces the running one and drops its preload', async () => {
    const { map, engine } = await create();

    map.easeTo({ zoom: 5 }, 1000);

    const cleared = engine.args('clearPreload').length;

    map.easeTo({ zoom: 7 }, 0);
    expect(engine.args('clearPreload').length).toBe(cleared + 1);
    frames.flush();
    expect(map.getCamera().zoom).toBe(7);
  });

  test('flyTo zooms out on a long move and ends on the camera asked for', async () => {
    const { map } = await create({ center: [2, 48], zoom: 12 });

    // The clock read before the flight starts: at most half of it has gone by at start + 500, however slow the machine
    const start = performance.now();

    map.flyTo({ center: [-74, 40.7], zoom: 12, pitch: 40 }, { duration: 1000 });
    frames.run(start + 500);
    expect(map.getCamera().zoom).toBeLessThan(8);
    frames.flush(50, start + 2000);

    const end = map.getCamera();

    expect(end.zoom).toBe(12);
    expect(end.pitch).toBeCloseTo(40, 9);
    expect(end.center[0]).toBeCloseTo(-74, 6);
    expect(end.center[1]).toBeCloseTo(40.7, 6);
  });

  test('flyTo crosses the antimeridian the short way', async () => {
    const { map } = await create({ center: [170, 0], zoom: 4 });

    map.flyTo({ center: [-170, 0] }, { duration: 1000 });

    const start = performance.now();

    [100, 300, 500, 700, 900].forEach((t) => {
      frames.run(start + t);

      const lon = map.getCamera().center[0];

      expect(Math.abs(lon)).toBeGreaterThan(165);
    });
    frames.flush(50, start + 2000);
    expect(map.getCamera().center[0]).toBeCloseTo(-170, 6);
  });

  test('flyTo without a move on the ground is a plain zoom', async () => {
    const { map } = await create({ center: [2, 48], zoom: 10 });

    map.flyTo({ zoom: 14 }, { duration: 1000 });

    const start = performance.now();

    frames.run(start + 500);

    const middle = map.getCamera();

    expect(middle.center[0]).toBeCloseTo(2, 9);
    expect(middle.zoom).toBeGreaterThan(10);
    expect(middle.zoom).toBeLessThan(14);
    frames.flush(50, start + 2000);
    expect(map.getCamera().zoom).toBe(14);
  });
});

describe('defaultEasing', () => {
  test('clamped to 0 and 1 at the ends', () => {
    expect(defaultEasing(0)).toBe(0);
    expect(defaultEasing(1)).toBe(1);
    expect(defaultEasing(-1)).toBe(0);
    expect(defaultEasing(2)).toBe(1);
  });

  test("CSS's ease curve: fast then slow, increasing", () => {
    // cubic-bezier(0.25, 0.1, 0.25, 1) at 0.5
    expect(defaultEasing(0.5)).toBeCloseTo(0.8024, 3);
    Array.from({ length: 100 }, (_, i) => i + 1).reduce((previous, i) => {
      const v = defaultEasing(i / 100);

      expect(v).toBeGreaterThanOrEqual(previous);

      return v;
    }, 0);
  });
});
