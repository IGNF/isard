/** The page's own CRS for a point cloud's file (the engine reads its WKT, the page gives the CRS a code names) */
import { describe, expect, test } from 'bun:test';
import { lambertConformalConic, registerCrs } from '../../src/generated/geodesy/geodesy.ts';
import { pageCrs } from '../../src/geodesy/page-crs.ts';

describe("the page's CRS for a file", () => {
  // The engine reads each file's WKT (`isard_geodesy::file_crs`); the page gives the CRS its EPSG code names

  test('a CRS built in by its code (the geodesy module); none for an unknown one', () => {
    expect(pageCrs()(undefined, 2154)?.code).toBe(2154);
    expect(pageCrs()(undefined, undefined)).toBeUndefined();
    // Neither built in nor registered: the engine says so (`give it as crs`)
    expect(pageCrs()(undefined, 2992)).toBeUndefined();
  });

  test('the `crs` option, its code when it names one', () => {
    const named = pageCrs('EPSG:2154')(undefined, undefined);

    expect(named?.code).toBe(2154);

    // Notre-Dame de Paris
    const [lon = 0, lat = 0] = named?.inverse(Float64Array.of(652_299, 6_861_633)) ?? [];

    expect(lon).toBeCloseTo(2.3499, 3);
    expect(lat).toBeCloseTo(48.853, 3);

    const metres = lambertConformalConic({ lat0: 41.75, lon0: -120.5, lat1: 43, lat2: 45.5, x0: 400000, y0: 0 });
    const feet = {
      forward: ([lon, lat]: [number, number]) => metres.forward([lon, lat]).map((v) => v / 0.3048),
      inverse: ([x, y]: [number, number]) => metres.inverse([x * 0.3048, y * 0.3048]),
    };
    const own = pageCrs(feet)(undefined, 2992);

    expect(own?.code).toBeUndefined();

    const [x = 0, y = 0] = own?.inverse(Float64Array.of(637_905, 851_210)) ?? [];

    // Autzen Stadium, Eugene (Oregon)
    expect(x).toBeCloseTo(-123.07, 1);
    expect(y).toBeCloseTo(44.06, 1);
  });

  test("a CRS registered for the file's code: the page's", () => {
    registerCrs(
      'EPSG:2992',
      lambertConformalConic({ lat0: 41.75, lon0: -120.5, lat1: 43, lat2: 45.5, x0: 400000, y0: 0 }),
    );

    expect(pageCrs()(undefined, 2992)?.code).toBe(2992);
  });
});
