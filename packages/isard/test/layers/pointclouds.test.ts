/** Point clouds: the CRS of a COPC file from its WKT, the palette of its classes, the handle's style and format, the
 * files of a cloud cut in tiles following the camera */
import { afterEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { lambertConformalConic } from '../../src/data/crs.ts';
import { lidarHdFiles } from '../../src/geoplateforme.ts';
import {
  CLASSIFICATIONS,
  classPalette,
  followFiles,
  type PointCloudFile,
  pointCloudCrs,
  wktCrs,
} from '../../src/layers/pointclouds.ts';
import type { LonLat } from '../../src/types.ts';
import type { Camera } from '../../src/wasm/isard_webgpu.js';

/** The WKT of a fixture of the point cloud crate (its LAS header and VLRs) */
const wkt = (file: string, start: string): string => {
  const bytes = readFileSync(join(import.meta.dir, '../../../../crates/pointcloud/tests/data', file));
  const text = new TextDecoder('latin1').decode(bytes);
  const from = text.indexOf(start);
  const end = text.indexOf('\0', from);

  return text.slice(from, end < 0 ? undefined : end);
};

const PARIS = wkt('paris_header.bin', 'PROJCS');
const AUTZEN = wkt('autzen_header.bin', 'COMPD_CS');

describe('the CRS of a WKT', () => {
  test('LiDAR HD: Lambert-93 in metres, its altitudes on the geoid', () => {
    expect(wktCrs(PARIS)).toEqual({ code: 2154, verticalScale: 1 });

    const crs = pointCloudCrs(PARIS, {});

    expect(crs.geoid).toBe(true);
    expect(crs.verticalScale).toBe(1);

    // Notre-Dame de Paris
    const [lon = 0, lat = 0] = crs.inverse(Float64Array.of(652_299, 6_861_633));

    expect(lon).toBeCloseTo(2.3499, 3);
    expect(lat).toBeCloseTo(48.853, 3);
    expect(pointCloudCrs(PARIS, { geoid: false, verticalScale: 2 })).toMatchObject({ geoid: false, verticalScale: 2 });
  });

  test('a compound CRS in feet: its code projected, its heights in US survey feet', () => {
    expect(wktCrs(AUTZEN)).toEqual({ code: 2992, verticalScale: 0.304800609601219 });
    // Not built in: the page gives it
    expect(() => pointCloudCrs(AUTZEN, {})).toThrow("crs` (proj4('EPSG:2992'))");

    const metres = lambertConformalConic({ lat0: 41.75, lon0: -120.5, lat1: 43, lat2: 45.5, x0: 400000, y0: 0 });
    const feet = {
      forward: ([lon, lat]: [number, number]) => metres.forward([lon, lat]).map((v) => v / 0.3048),
      inverse: ([x, y]: [number, number]) => metres.inverse([x * 0.3048, y * 0.3048]),
    };
    const crs = pointCloudCrs(AUTZEN, { crs: feet });

    expect(crs.geoid).toBe(false);

    const [lon = 0, lat = 0] = crs.inverse(Float64Array.of(637_905, 851_210));

    // Autzen Stadium, Eugene (Oregon)
    expect(lon).toBeCloseTo(-123.07, 1);
    expect(lat).toBeCloseTo(44.06, 1);
  });

  test('no WKT: the crs option, else an error', () => {
    expect(() => pointCloudCrs(undefined, {})).toThrow('names no CRS');
    expect(pointCloudCrs(undefined, { crs: 'EPSG:3946' }).geoid).toBe(true);
    expect(pointCloudCrs(undefined, { crs: 'EPSG:32631' }).geoid).toBe(false);
    // A WKT naming Lambert-93 without its code; WKT2 ids
    expect(wktCrs('PROJCS["RGF93 / Lambert-93",GEOGCS["RGF93"]]').code).toBe(2154);
    expect(wktCrs('PROJCRS["WGS 84 / UTM 31N",BASEGEOGCRS["WGS 84",ID["EPSG",4326]],ID["EPSG",32631]]').code).toBe(
      32631,
    );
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
});

describe('a cloud cut in tiles', () => {
  /** A camera the test moves, its 'moveend' listeners called by `stop` */
  const fakeMap = (camera: Camera) => {
    const listeners = new Set<() => void>();

    return {
      camera,
      getCamera: () => camera,
      getBounds: (): [number, number, number, number] => [
        camera.center[0] - 0.1,
        camera.center[1] - 0.1,
        camera.center[0] + 0.1,
        camera.center[1] + 0.1,
      ],
      on: (_type: string, listener: () => void) => {
        listeners.add(listener);

        return () => listeners.delete(listener);
      },
      stop: () => {
        listeners.forEach((listener) => {
          listener();
        });
      },
      listening: () => listeners.size,
    };
  };

  /** Tiles of 0.01° east of the center, the nearest last */
  const tiles = (center: LonLat, n: number): PointCloudFile[] =>
    Array.from({ length: n }, (_, i) => {
      const west = center[0] + (n - 1 - i) * 0.01;

      return {
        url: `https://example.org/${n - 1 - i}.copc.laz`,
        bbox: [west, center[1], west + 0.01, center[1] + 0.01],
      };
    });

  const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

  test('the files nearest the center opened, none under the zoom, none once removed', async () => {
    const map = fakeMap({ center: [2.35, 48.85], zoom: 15, pitch: 0, bearing: 0 });
    const opened: string[][] = [];
    const layer = { setFiles: (urls: string[]) => opened.push(urls), whenRemoved: [] as (() => void)[] };

    followFiles(map, layer, { files: async (_, { center }) => tiles(center, 5), maxFiles: 3 });
    await settle();
    expect(opened.at(-1)).toEqual(['0', '1', '2'].map((i) => `https://example.org/${i}.copc.laz`));

    map.camera.zoom = 12;
    map.stop();
    await settle();
    expect(opened.at(-1)).toEqual([]);

    layer.whenRemoved.forEach((stop) => {
      stop();
    });
    expect(map.listening()).toBe(0);
  });

  test('a request overtaken by the next is dropped', async () => {
    const map = fakeMap({ center: [2.35, 48.85], zoom: 15, pitch: 0, bearing: 0 });
    const opened: string[][] = [];
    const layer = { setFiles: (urls: string[]) => opened.push(urls), whenRemoved: [] as (() => void)[] };
    const asked: AbortSignal[] = [];

    followFiles(map, layer, {
      files: (_, { center, signal }) => {
        asked.push(signal);

        return new Promise((resolve) => setTimeout(() => resolve(tiles(center, 1)), 5));
      },
    });
    map.stop();
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(asked[0]?.aborted).toBe(true);
    expect(opened.length).toBe(1);
  });
});

describe('lidarHdFiles', () => {
  const original = globalThis.fetch;

  afterEach(() => {
    globalThis.fetch = original;
  });

  test('the WFS of the tiles near the center: their COPC files and boxes', async () => {
    const asked: URL[] = [];

    globalThis.fetch = (async (input: URL) => {
      asked.push(new URL(input));

      return Response.json({
        type: 'FeatureCollection',
        numberMatched: 2,
        features: [
          {
            type: 'Feature',
            properties: { url_npl: 'https://data.geopf.fr/a.copc.laz' },
            geometry: {
              type: 'MultiPolygon',
              coordinates: [
                [
                  [
                    [2.34, 48.86],
                    [2.36, 48.86],
                    [2.36, 48.87],
                    [2.34, 48.86],
                  ],
                ],
              ],
            },
          },
          {
            type: 'Feature',
            properties: {},
            geometry: {
              type: 'Polygon',
              coordinates: [
                [
                  [0, 0],
                  [1, 1],
                ],
              ],
            },
          },
        ],
      });
    }) as unknown as typeof fetch;

    const files = await lidarHdFiles([0, 40, 10, 50], { center: [2.35, 48.86], signal: new AbortController().signal });

    expect(files).toEqual([{ url: 'https://data.geopf.fr/a.copc.laz', bbox: [2.34, 48.86, 2.36, 48.87] }]);
    expect(asked[0]?.searchParams.get('TYPENAMES')).toBe('IGNF_LIDAR-HD_METADONNEE:metadata');
    // Within 4 km of the center, not the whole view
    const [south = 0, west = 0, north = 0, east = 0] = (asked[0]?.searchParams.get('BBOX') ?? '')
      .split(',')
      .map(Number);

    expect(north - south).toBeCloseTo((2 * 4) / 111.32, 3);
    expect(east - west).toBeLessThan(0.2);
    // A view away from the center: nothing asked
    expect(
      await lidarHdFiles([10, 40, 11, 41], { center: [2.35, 48.86], signal: new AbortController().signal }),
    ).toEqual([]);
  });
});
