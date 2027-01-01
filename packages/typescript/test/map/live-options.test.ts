/** The options a map takes again after its creation */
import { expect, test } from 'bun:test';
import { LIVE_OPTIONS } from '../../src/map/live-options.ts';
import type { GeoMap } from '../../src/map.ts';
import type { Gestures } from '../../src/types.ts';

test('the hillshade changes the default basemap too, and a basemap taken away gives the default back', () => {
  const set: unknown[][] = [];
  const map = { setBasemap: (...args: unknown[]) => set.push(args) } as unknown as GeoMap;

  LIVE_OPTIONS.hillshade?.(map, { hillshade: 0.5 });
  LIVE_OPTIONS.basemap?.(map, {});
  LIVE_OPTIONS.basemap?.(map, { body: 'moon' });
  LIVE_OPTIONS.hillshade?.(map, { preset: 'ign', hillshade: 0.5 });
  expect(set).toEqual([
    ['osm-positron', 0.5],
    ['osm-positron', 0],
    ['none', 0],
    ['ign-plan-grey-vector', 0.5],
  ]);
  // One function: a change of the two sets them once
  expect(LIVE_OPTIONS.basemap).toBe(LIVE_OPTIONS.hillshade);
});

test('gestures changed are set, those left out back to their defaults', () => {
  const set: Gestures[] = [];
  const map = { setGestures: (gestures: Gestures) => set.push(gestures) } as unknown as GeoMap;

  LIVE_OPTIONS.gestures?.(map, { gestures: { doubleClickZoom: false } });
  LIVE_OPTIONS.gestures?.(map, {});
  expect(set.map((gestures) => gestures.doubleClickZoom)).toEqual([false, true]);
  expect(set.map((gestures) => gestures.dragPan)).toEqual([true, true]);
});

test("a relief or a projection taken away gives its preset's back", () => {
  const set: unknown[][] = [];
  const map = {
    setTerrain: (terrain: unknown) => set.push(['terrain', terrain]),
    setProjection: (projection: unknown) => set.push(['projection', projection]),
  } as unknown as GeoMap;

  LIVE_OPTIONS.terrain?.(map, { preset: 'ign-3d' });
  LIVE_OPTIONS.projection?.(map, { preset: 'ign', projection: undefined });
  expect(set).toEqual([
    ['terrain', { model: 'ign' }],
    ['projection', 'mercator'],
  ]);
});
