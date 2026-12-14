/** Point clouds: the page's own CRS for a file (the engine reads its WKT), the palette of its classes, the handle's style and format, the
 * files of a cloud cut in tiles (their sources: the engine reads them) */
import { describe, expect, test } from 'bun:test';
import { LIDAR_HD_FOOTPRINTS, lidarHd, lidarHdFiles } from '../../src/cartography/geoplateforme.ts';
import { lambertConformalConic, registerCrs } from '../../src/geodesy/geodesy.api.ts';
import { CLASSIFICATIONS, classPalette, ownCrs, vpcFiles } from '../../src/lidar/pointclouds.ts';
import { isStyle } from '../../src/style/vectorstyle.ts';

describe("the page's CRS for a file", () => {
  // The engine reads each file's WKT (`isard_geodesy::file_crs`); the page gives the CRS its EPSG code names

  test('a CRS built in by its code (the geodesy module); none for an unknown one', () => {
    expect(ownCrs({})(undefined, 2154)?.code).toBe(2154);
    expect(ownCrs({})(undefined, undefined)).toBeUndefined();
    // Neither built in nor registered: the engine says so (`give it as crs`)
    expect(ownCrs({})(undefined, 2992)).toBeUndefined();
  });

  test('the `crs` option, its code when it names one', () => {
    const named = ownCrs({ crs: 'EPSG:2154' })(undefined, undefined);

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
    const own = ownCrs({ crs: feet })(undefined, 2992);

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

    expect(ownCrs({})(undefined, 2992)?.code).toBe(2992);
  });
});

describe('classes', () => {
  test('the palette: the defaults, the page over them, unknown classes grey', () => {
    const p = classPalette({ 2: { color: '#ff0000' }, 6: { visible: false } });

    expect([...p.subarray(8, 12)]).toEqual([255, 0, 0, 255]);
    expect(p[6 * 4 + 3]).toBe(0);
    // Noise hidden by default, ground brown
    expect(p[7 * 4 + 3]).toBe(0);
    expect(CLASSIFICATIONS[2]?.visible).toBe(true);
    expect([...p.subarray(200 * 4, 200 * 4 + 4)]).toEqual([200, 200, 200, 255]);
    expect(p.length).toBe(1024);
  });

  test("each default class's bytes its color's, as the engine's (`isard_lidar::style::palette`)", () => {
    const p = classPalette();

    for (const [code, { color }] of Object.entries(CLASSIFICATIONS)) {
      const hex = [1, 3, 5].map((i) => Number.parseInt(color.slice(i, i + 2), 16));

      expect([...p.subarray(Number(code) * 4, Number(code) * 4 + 3)]).toEqual(hex);
    }
  });
});

describe('a cloud cut in tiles: files the engine reads (`isard_layers::lidar::files`)', () => {
  test("a VPC's URL against the page; a VPC itself in a data: URL, read as written", () => {
    const vpc = {
      type: 'FeatureCollection' as const,
      features: [{ bbox: [2.3, 48.8, 2.31, 48.81], assets: { data: { href: 'https://h.org/a.copc.laz' } } }],
    };
    const given = vpcFiles(vpc);

    expect(vpcFiles('https://h.org/survey/all.vpc')).toEqual({ vpc: 'https://h.org/survey/all.vpc' });
    expect('vpc' in given && given.vpc.startsWith('data:application/json,')).toBe(true);
    expect('vpc' in given && JSON.parse(decodeURIComponent(given.vpc.slice('data:application/json,'.length)))).toEqual(
      vpc,
    );
  });

  test("LiDAR HD's: the engine's own source, from zoom 14 by classes with EDL", () => {
    expect(lidarHdFiles).toEqual({ lidarHd: true });
    expect(lidarHd()).toMatchObject({ files: lidarHdFiles, minZoom: 14, colorBy: 'classification', edl: true });
  });
});

describe('LIDAR_HD_FOOTPRINTS', () => {
  test('a style for each vector tiles of LiDAR HD: one vector source each, its layers on it', () => {
    Object.values(LIDAR_HD_FOOTPRINTS).forEach((style) => {
      const sources = Object.entries(style.sources);

      expect(isStyle(style)).toBe(true);
      // A style's tiles come from its first vector source: one only
      expect(sources).toHaveLength(1);
      expect(style.layers.every((layer) => layer.source === sources[0]?.[0])).toBe(true);
    });
    expect(LIDAR_HD_FOOTPRINTS.blocks.sources.blocks?.tiles?.[0]).toContain('IGNF_NUAGES-DE-POINTS-LIDAR-HD-chantier');
    expect(LIDAR_HD_FOOTPRINTS.tiles.sources.tiles?.tiles?.[0]).toContain('IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit');
  });
});
