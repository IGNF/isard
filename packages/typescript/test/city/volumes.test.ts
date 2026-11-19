/** Volumes between a floor and a ceiling: their shapes, their heights handed to the engine, points and tracks tested */
import { describe, expect, test } from 'bun:test';
import { circleRing, flightLevel, rangeRings, volumeShapes, volumeStyle } from '../../src/city/volumes.ts';
import type { Feature } from '../../src/data/features.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

/** Metres between two points on the sphere */
const metres = ([a = 0, b = 0]: readonly number[], [c = 0, d = 0]: readonly number[]) => {
  const r = Math.PI / 180;
  const h = Math.sin(((d - b) * r) / 2) ** 2 + Math.cos(b * r) * Math.cos(d * r) * Math.sin(((c - a) * r) / 2) ** 2;

  return 2 * 6_371_008.8 * Math.asin(Math.sqrt(h));
};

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

describe('volume shapes', () => {
  test("a point's circle at its radius, a line's corridor its width across, round at its ends", () => {
    const style = volumeStyle<Record<string, unknown>>({ data: [], radius: 5000, width: 2000 });
    const [[circle = []] = []] = volumeShapes({ ...ZONE, properties: {} }, style, 0);

    expect(circle).toHaveLength(73);
    circle.forEach((p) => {
      expect(metres(p, [7, 45])).toBeCloseTo(5000, 3);
    });

    const line: Feature = {
      type: 'Feature',
      properties: {},
      geometry: {
        type: 'LineString',
        coordinates: [
          [5, 45],
          [5.1, 45],
          [5.1, 45.1],
        ],
      },
    };
    const [[corridor = []] = []] = volumeShapes(line, style, 0);
    // Its sides 1 km from the line: the first point's offset, either side
    expect(metres(corridor[0] ?? [], [5, 45])).toBeCloseTo(1000, 0);
    expect(Math.abs((corridor[0]?.[1] ?? 0) - 45)).toBeGreaterThan(0.008);
    // Its ends round: 1 km beyond them
    expect(Math.max(...corridor.map((p) => metres(p, [5, 45])))).toBeGreaterThan(990);
    expect(corridor.at(0)).toEqual(corridor.at(-1));
  });

  test('flight levels in metres above the sea; range rings and their labels north of the center', () => {
    expect(flightLevel(95)).toBeCloseTo(2895.6, 6);

    const { rings, labels } = rangeRings([5.9, 45.1], [500, 10_000]);

    expect(rings.features.map((f) => f.properties.label)).toEqual(['500 m', '10 km']);
    const north = labels.features[1]?.geometry;

    expect(metres(north?.type === 'Point' ? north.coordinates : [], [5.9, 45.1])).toBeCloseTo(10_000, 3);
    expect(circleRing([0, 0], 1000, 4)).toHaveLength(5);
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

    const [points, ringStart, polygonStart, feature, count] = engine.last('addVolumes') ?? [];

    expect(count).toBe(2);
    // The area's ring (five points) and the circle's (73)
    expect(Array.from(ringStart as Uint32Array)).toEqual([0, 5, 78]);
    expect(Array.from(polygonStart as Uint32Array)).toEqual([0, 1, 2]);
    expect(Array.from(feature as Uint32Array)).toEqual([0, 1]);
    expect((points as Float64Array).length).toBe(2 * 78);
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

  test('a point tested against them: within the shape, between its floor and ceiling, above the ground there', async () => {
    const { map, engine } = await create();
    const layer = map.addVolumes({
      data: [AREA, ZONE],
      floor: (p) => (p.name === 'R' ? 100 : 500),
      ceiling: 3000,
      floorReference: (p) => (p.name === 'R' ? 'ground' : 'sea'),
      radius: 5000,
    });

    engine.elevation = 2000;
    expect(layer.at([5.5, 45.5, 1000])).toEqual([0]);
    expect(layer.at([5.5, 45.5, 400])).toEqual([]);
    expect(layer.at([5.5, 45.5, 3100])).toEqual([]);
    // The zone's floor 100 m above ground at 2000 m
    expect(layer.at([7, 45.01, 2050])).toEqual([]);
    expect(layer.at([7, 45.01, 2150])).toEqual([1]);
    expect(layer.at([7.2, 45, 2150])).toEqual([]);

    layer.setFilter((p) => p.name !== 'R');
    expect(layer.at([7, 45.01, 2150])).toEqual([]);
  });

  test('a track through them: the stretches it spends in each', async () => {
    const { map, engine } = await create();
    const layer = map.addVolumes({ data: [AREA, ZONE], floor: 0, ceiling: 3000, radius: 5000 });

    engine.elevation = 0;
    expect(
      layer.along([
        [4.5, 45.5, 1000],
        [5.2, 45.5, 1000],
        [5.8, 45.5, 1000],
        [5.8, 45.5, 4000],
        [5.9, 45.5, 1000],
        [7, 45, 1000],
      ]),
    ).toEqual([
      { feature: 0, from: 1, to: 2 },
      { feature: 0, from: 4, to: 4 },
      { feature: 1, from: 5, to: 5 },
    ]);
  });
});
