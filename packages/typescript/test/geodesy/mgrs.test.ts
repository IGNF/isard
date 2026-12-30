import { describe, expect, test } from 'bun:test';
import { typedCoordinates } from 'isard/ui';
import { addMgrsGrid, type MgrsGridHost } from '../../src/cartography/coordinate-grids.ts';
import type { Feature } from '../../src/data/features.ts';
import { fromMgrs, fromUtm, latitudeBand, toMgrs, toUtm, utmZone } from '../../src/generated/geodesy/geodesy.ts';
import type { LonLat } from '../../src/types.ts';

/**
 * Reference points: longitude, latitude, then the zone's easting and northing from PROJ 9.8 (`cs2cs EPSG:4326
 * EPSG:326zz` or `327zz`), and the MGRS position they write: the Eiffel Tower, the Washington Monument, the Sydney
 * Opera House (south, an even zone), Christ the Redeemer, Bergen (Norway's 32 V)
 */
const REFERENCES: [LonLat, number, number, string][] = [
  [[2.2945, 48.8584], 448252.0014, 5411954.9099, '31U DQ 48252 11954'],
  [[-77.0365, 38.8895], 323373.9778, 4306485.5648, '18S UJ 23373 06485'],
  [[151.2153, -33.8568], 334900.5697, 6252288.7529, '56H LH 34900 52288'],
  [[-43.2105, -22.9519], 683476.5091, 7460687.3082, '23K PQ 83476 60687'],
  [[5.33, 60.39], 297780.8383, 6700479.428, '32V KN 97780 00479'],
];

describe('UTM and MGRS', () => {
  test("a position's zone, easting and northing as PROJ gives them, and back", () => {
    REFERENCES.forEach(([lonLat, easting, northing]) => {
      const utm = toUtm(lonLat);

      expect(utm.easting).toBeCloseTo(easting, 2);
      expect(utm.northing).toBeCloseTo(northing, 2);
      expect(fromUtm(utm)[0]).toBeCloseTo(lonLat[0], 8);
      expect(fromUtm(utm)[1]).toBeCloseTo(lonLat[1], 8);
    });
    // Norway's and Svalbard's exceptions
    expect(utmZone([5.33, 60.39])).toBe(32);
    expect(utmZone([5.33, 50])).toBe(31);
    expect(utmZone([15, 78])).toBe(33);
    expect([latitudeBand(-80), latitudeBand(0), latitudeBand(48.9), latitudeBand(83)]).toEqual(['C', 'N', 'U', 'X']);
    expect(() => toUtm([0, 85])).toThrow();
  });

  test('written to the metre, to 10 km, and read back to the middle of the square it names', () => {
    REFERENCES.forEach(([lonLat, , , mgrs]) => {
      expect(toMgrs(lonLat)).toBe(mgrs);

      const read = fromMgrs(mgrs);
      const back = toUtm(read.lonLat);
      const utm = toUtm(lonLat);

      expect(read.precision).toBe(1);
      expect(Math.abs(back.easting - Math.floor(utm.easting) - 0.5)).toBeLessThan(1e-3);
      expect(Math.abs(back.northing - Math.floor(utm.northing) - 0.5)).toBeLessThan(1e-3);
    });
    expect(toMgrs([2.2945, 48.8584], 1)).toBe('31U DQ 4 1');
    expect(toMgrs([2.2945, 48.8584], 0)).toBe('31U DQ');
    expect(fromMgrs('31udq4811').precision).toBe(1000);
    expect(toMgrs(fromMgrs('31U DQ 4 1').lonLat, 1)).toBe('31U DQ 4 1');
    expect(() => fromMgrs('31U DQ 482 11')).toThrow();
    expect(() => fromMgrs('Paris')).toThrow();
  });

  test('typed in the search box: the place at the middle of its square', () => {
    const place = typedCoordinates('31U DQ 48252 11954');

    expect(place?.kind).toBe('coordinates');
    expect(place?.lonLat[0]).toBeCloseTo(2.2945, 4);
    expect(place?.lonLat[1]).toBeCloseTo(48.8584, 4);
    expect(typedCoordinates('31U DQ 482')).toBeUndefined();
  });
});

/** A map over `bounds`, its layers recording each data they are given */
const host = (bounds: [number, number, number, number], perPixel: number) => {
  const data: { lines: Feature[][]; labels: Feature<{ text: string }>[][] } = { lines: [], labels: [] };
  const map = {
    coordinateGridsUrl: new URL('../../src/generated/wasm/isard_coordinate_grids_bg.wasm', import.meta.url),
    getBounds: () => bounds,
    metersPerPixel: () => perPixel,
    addLines: (o: { data: Feature[] }) => {
      data.lines.push(o.data);

      return { setData: (d: Feature[]) => data.lines.push(d), remove: () => undefined };
    },
    addSymbols: (o: { data: Feature<{ text: string }>[] }) => {
      data.labels.push(o.data);

      return { setData: (d: Feature<{ text: string }>[]) => data.labels.push(d), remove: () => undefined };
    },
    on: () => () => undefined,
  } as unknown as MgrsGridHost;

  return { map, data };
};

const texts = (features: Feature<{ text: string }>[] | undefined) => (features ?? []).map((f) => f.properties.text);

describe('MGRS grid', () => {
  test('far out, the zones and bands named', async () => {
    const { map, data } = host([-5, 42, 8, 51], 5000);
    const grid = addMgrsGrid(map);

    await grid.ready;
    expect(grid.spacing).toBe(0);
    expect(texts(data.labels.at(-1))).toEqual(expect.arrayContaining(['30T', '31U', '32T']));
  });

  test("the 100 km squares named, then the kilometre lines straight in the zone's projection", async () => {
    const wide = host([1, 48, 4, 50], 500);
    const wideGrid = addMgrsGrid(wide.map);

    await wideGrid.ready;
    expect(wideGrid.spacing).toBe(100_000);
    expect(texts(wide.data.labels.at(-1))).toEqual(expect.arrayContaining(['DP', 'DQ', 'EQ']));

    const near = host([2.28, 48.85, 2.31, 48.87], 5);
    const nearGrid = addMgrsGrid(near.map);

    await nearGrid.ready;
    expect(nearGrid.spacing).toBe(1000);

    // The first line: a line of easting, its points along it
    const first = near.data.lines.at(-1)?.[0]?.geometry;
    const eastings =
      first?.type === 'LineString' ? first.coordinates.map(([lon = 0, lat = 0]) => toUtm([lon, lat], 31).easting) : [];

    expect(eastings.length).toBeGreaterThan(3);

    expect(Math.max(...eastings) - Math.min(...eastings)).toBeLessThan(1e-3);
    expect(Math.round(eastings[0] ?? 0) % 1000).toBe(0);
    expect(texts(near.data.labels.at(-1))).toEqual(expect.arrayContaining(['48', '12']));
  });
});
