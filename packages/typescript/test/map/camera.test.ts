/** The camera's methods, generated from their Rust declarations (`isard_map::navigation::api`): each one hands the
 * engine the page's values as they are; merging, the options' defaults, the easing sampled, the box framed and the
 * trajectories are the engine's (crates/domain/map/tests/flights.rs) */

import { describe, expect, test } from 'bun:test';
import type { CameraTarget } from '../../src/types.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

describe('camera', () => {
  test('easeTo, flyTo and fitBounds hand the engine the camera and the options as given', async () => {
    const { map, engine } = await create();
    const easing = (t: number) => t * t;

    map.easeTo({ zoom: 7 }, { duration: 300, easing });
    expect(engine.last('easeTo')).toEqual([{ zoom: 7 }, { duration: 300, easing }]);
    map.easeTo({ bearing: 10 });
    expect(engine.last('easeTo')).toEqual([{ bearing: 10 }, undefined]);
    map.flyTo({ center: [-74, 40.7] }, { curve: 2 });
    expect(engine.last('flyTo')).toEqual([{ center: [-74, 40.7] }, { curve: 2 }]);
    map.fitBounds([4, 44, 5, 45], { fly: true });
    expect(engine.last('fitBounds')).toEqual([[4, 44, 5, 45], { fly: true }]);
  });

  test("a center as MapLibre's objects and a move with its options in one object, as the engine reads them", async () => {
    const { map, engine } = await create({ center: { lng: 1, lat: 44 } });
    const target: CameraTarget = { center: { lng: 5, lat: 45 } };
    const flight = { center: { lng: 2.35, lat: 48.85 }, zoom: 12, duration: 500, curve: 1.2 };

    expect(map.getCamera().center).toEqual([1, 44]);
    // What these calls take is checked by the types too (`bun run typecheck`)
    map.flyTo(flight);
    map.easeTo({ center: { lon: 2.35, lat: 48.85 }, duration: 300 });
    map.easeTo(target, 200);
    expect(engine.last('flyTo')?.[0]).toBe(flight);
    expect(engine.args('easeTo')).toEqual([
      [{ center: { lon: 2.35, lat: 48.85 }, duration: 300 }, undefined],
      [target, 200],
    ]);

    // The camera read stays a pair
    const { center }: { center: [lon: number, lat: number] } = map.getCamera();

    expect(center).toHaveLength(2);
  });

  test('setCamera merges a partial camera; getCamera and getBounds read the engine', async () => {
    const { map } = await create({ center: [1, 2], zoom: 3, pitch: 10, bearing: 20 });

    map.setCamera({ zoom: 6 });
    expect(map.getCamera()).toEqual({ center: [1, 2], zoom: 6, pitch: 10, bearing: 20 });
    expect(map.getBounds()).toEqual([1, 2, 3, 4]);
  });

  test('a street-level eye kept by the engine, left by setCamera', async () => {
    const { map } = await create();

    map.setFirstPerson({ lonLat: [2.35, 48.85], bearing: 30 });
    expect(map.getFirstPerson()).toMatchObject({ lonLat: [2.35, 48.85], bearing: 30, height: 1.7 });
    map.setCamera({ zoom: 10 });
    expect(map.getFirstPerson()).toBeUndefined();
  });
});
