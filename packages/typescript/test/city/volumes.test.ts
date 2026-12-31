/** Volumes between a floor and a ceiling: their features and heights handed to the engine (their shapes made, points
 * and tracks tested there: `isard_layers::city::volumes`) */
import { describe, expect, test } from 'bun:test';
import { flightLevel } from '../../src/city/volumes.ts';
import type { Feature } from '../../src/data/features.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

const AREA: Feature<{ name: string }> = {
  type: 'Feature',
  properties: { name: 'CTR' },
  geometry: {
    type: 'Polygon',
    coordinates: [
      [
        [5, 45],
        [6, 45],
        [6, 46],
        [5, 46],
        [5, 45],
      ],
    ],
  },
};
const ZONE: Feature<{ name: string }> = {
  type: 'Feature',
  properties: { name: 'R' },
  geometry: { type: 'Point', coordinates: [7, 45] },
};

describe('flight levels', () => {
  test('in metres above the sea', () => {
    expect(flightLevel(95)).toBeCloseTo(2895.6, 6);
  });
});

describe('volume layers', () => {
  test("their polygons and the features' floors and ceilings handed to the engine", async () => {
    const { map, engine } = await create();

    map.addVolumes({
      data: [AREA, ZONE],
      floor: (p) => (p.name === 'R' ? 0 : 500),
      ceiling: (_, i) => [flightLevel(65), 3000][i] ?? 0,
      floorReference: (p) => (p.name === 'R' ? 'ground' : 'sea'),
      radius: 5000,
      outlineColor: '#fff',
    });

    const [points, ringStart, polygonStart, polygonFeature, centers, pointFeature, , , , radius, , count] =
      engine.last('addVolumes') ?? [];

    expect(count).toBe(2);
    // The area's ring (five points, in longitudes and latitudes), the zone's point and its radius: its circle made there
    expect(Array.from(points as Float64Array).slice(0, 4)).toEqual([5, 45, 6, 45]);
    expect(Array.from(ringStart as Uint32Array)).toEqual([0, 5]);
    expect(Array.from(polygonStart as Uint32Array)).toEqual([0, 1]);
    expect(Array.from(polygonFeature as Uint32Array)).toEqual([0]);
    expect(Array.from(centers as Float64Array)).toEqual([7, 45]);
    expect(Array.from(pointFeature as Uint32Array)).toEqual([1]);
    expect(Array.from(radius as Float64Array)).toEqual([5000, 5000]);
    expect(Array.from(engine.last('setVolumeHeights')?.[1] as Float32Array)).toEqual([
      500,
      Math.fround(flightLevel(65)),
      1,
      1,
      0,
      3000,
      0,
      1,
    ]);
  });

  test('MapLibre expressions of their properties; those a filter expression leaves out not tested', async () => {
    const { map, engine } = await create();
    const layer = map.addVolumes({
      data: [AREA, ZONE],
      floor: ['case', ['==', ['get', 'name'], 'R'], 0, 500],
      ceiling: ['*', ['length', ['get', 'name']], 1000],
      floorReference: ['match', ['get', 'name'], 'R', 'ground', 'sea'],
      radius: ['*', ['length', ['get', 'name']], 5000],
      filter: ['==', ['get', 'name'], 'R'],
    });

    expect(Array.from(engine.last('addVolumes')?.[9] as Float64Array)).toEqual([15000, 5000]);
    expect(Array.from(engine.last('setVolumeHeights')?.[1] as Float32Array)).toEqual([500, 3000, 1, 1, 0, 1000, 0, 1]);

    layer.at([7, 45, 100]);
    expect(Array.from(engine.last('volumesAt')?.[2] as Uint8Array)).toEqual([0, 1]);
  });

  test('an expression without a value for one volume: that one not drawn, the others at their heights', async () => {
    const { map, engine } = await create();

    const data: Feature<{ name: string; levels?: number }>[] = [
      AREA,
      { ...ZONE, properties: { ...ZONE.properties, levels: 2 } },
    ];

    map.addVolumes({
      data,
      floor: 0,
      ceiling: ['*', ['get', 'levels'], 100],
    });

    const heights = Array.from(engine.last('setVolumeHeights')?.[1] as Float32Array);

    expect([heights[1], heights[5]]).toEqual([Number.NaN, 200]);
  });

  test('a ceiling reference without a value: the sea, the default', async () => {
    const { map, engine } = await create();

    map.addVolumes({ data: [AREA], floor: 0, ceiling: 300, ceilingReference: ['get', 'reference'] });

    expect(Array.from(engine.last('setVolumeHeights')?.[1] as Float32Array)).toEqual([0, 300, 0, 1]);
  });

  test('a refused style leaves the shapes as they are, and the next radius makes them again', async () => {
    const { map, engine } = await create();
    const layer = map.addVolumes({ data: [ZONE], ceiling: 1000, radius: 100 });

    expect(() => layer.setStyle({ radius: 500, color: 'nocolor' })).toThrow('nocolor');
    expect(engine.args('setVolumes')).toHaveLength(0);
    layer.setStyle({ radius: 500 });
    expect(Array.from(engine.last('setVolumes')?.[10] as Float64Array)).toEqual([500]);
  });

  test('a filter function is asked again at each point tested: what it reads may have changed', async () => {
    const { map, engine } = await create();
    let shown = 'CTR';
    const layer = map.addVolumes({ data: [AREA, ZONE], ceiling: 1000, filter: (p) => p.name === shown });

    layer.at([7, 45, 100]);
    expect(Array.from(engine.last('volumesAt')?.[2] as Uint8Array)).toEqual([1, 0]);
    shown = 'R';
    layer.at([7, 45, 100]);
    expect(Array.from(engine.last('volumesAt')?.[2] as Uint8Array)).toEqual([0, 1]);
  });

  test('a filter expression is asked again of the features given by `setData`', async () => {
    const { map, engine } = await create();
    const layer = map.addVolumes({ data: [AREA, ZONE], ceiling: 1000, filter: ['==', ['get', 'name'], 'R'] });
    const tested = () => {
      layer.at([7, 45, 100]);

      return Array.from(engine.last('volumesAt')?.[2] as Uint8Array);
    };

    expect(tested()).toEqual([0, 1]);
    layer.setData([ZONE, AREA, ZONE]);
    expect(tested()).toEqual([1, 0, 1]);
  });

  test('an expression that gives no floor or no ceiling: not a number, so no volume; a function giving null: 0', async () => {
    const { map, engine } = await create();
    const data = [AREA, { ...ZONE, properties: { name: 'R', low: 100, high: 900 } }];
    const heights = () => Array.from(engine.last('setVolumeHeights')?.[1] as Float32Array);
    const layer = map.addVolumes({ data, floor: ['get', 'low'], ceiling: 1000 });

    expect(heights()).toEqual([Number.NaN, 1000, 0, 1, 100, 1000, 0, 1]);
    layer.setStyle({ floor: 0, ceiling: ['coalesce', ['get', 'high'], ['get', 'low']] });
    expect(heights()).toEqual([0, Number.NaN, 0, 1, 0, 900, 0, 1]);
    // A null of the data's
    layer.setStyle({ floor: () => null as unknown as number, ceiling: 1000 });
    expect(heights()).toEqual([0, 1000, 0, 1, 0, 1000, 0, 1]);
  });

  test("the buildings' roofs and their heights, by function and by expression", async () => {
    const { map, engine } = await create();
    const layer = map.addExtrusions({
      data: [AREA, AREA],
      height: 10,
      roof: ['match', ['get', 'name'], 'CTR', 'gabled', 'flat'],
      roofHeight: (_, i) => i + 1,
    });

    expect(engine.last('setExtrusionBatch')?.[7]).toEqual(['gabled', 'gabled']);
    expect(Array.from(engine.last('setExtrusionBatch')?.[8] as Float32Array)).toEqual([1, 2]);

    layer.setStyle({ roofHeight: ['length', ['get', 'name']] });
    expect(Array.from(engine.last('setExtrusionBatch')?.[8] as Float32Array)).toEqual([3, 3]);
  });
});
