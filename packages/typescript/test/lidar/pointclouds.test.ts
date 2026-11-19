/** Point clouds: the CRS of a COPC file from its WKT, the palette of its classes, the handle's style and format, the
 * files of a cloud cut in tiles following the camera */
import { afterEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { LIDAR_HD_FOOTPRINTS, lidarHdFiles } from '../../src/cartography/geoplateforme.ts';
import { lambertConformalConic } from '../../src/geodesy/crs.ts';
import {
  CLASSIFICATIONS,
  classPalette,
  followFiles,
  type PointCloudFile,
  pointCloudCrs,
  vpcFiles,
  wktCrs,
} from '../../src/lidar/pointclouds.ts';
import { isStyle } from '../../src/style/vectorstyle.ts';
import type { LonLat } from '../../src/types.ts';
import type { Camera } from '../../src/wasm/isard_webgpu.js';
import { boxesTile } from '../shared/mvt-writer.ts';

/** The WKT of a fixture of the point cloud crate (its LAS header and VLRs) */
const wkt = (file: string, start: string): string => {
  const bytes = readFileSync(join(import.meta.dir, '../../../../crates/lidar/data', file));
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
    // A Potree's projection in proj4, or an EPT's EPSG code alone
    expect(wktCrs('+proj=utm +zone=31 +datum=WGS84 +units=m +no_defs').code).toBe(32631);
    expect(wktCrs('+proj=utm +zone=21 +south +ellps=WGS84').code).toBe(32721);
    expect(
      wktCrs('+proj=lcc +lat_1=49 +lat_2=44 +lat_0=46.5 +lon_0=3 +x_0=700000 +y_0=6600000 +ellps=GRS80 +units=m').code,
    ).toBe(2154);
    expect(wktCrs('+init=epsg:3857').code).toBe(3857);
    expect(wktCrs('EPSG:3857').code).toBe(3857);
    expect(wktCrs('+proj=tmerc +lat_0=0').code).toBeUndefined();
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

  test('the files open stay rather than give their place to others hardly nearer', async () => {
    const map = fakeMap({ center: [2.35, 48.85], zoom: 15, pitch: 0, bearing: 0 });
    const opened: string[][] = [];
    const layer = { setFiles: (urls: string[]) => opened.push(urls), whenRemoved: [] as (() => void)[] };
    // Five tiles in a row east of 2.35
    const row = tiles([2.35, 48.85], 5);

    followFiles(map, layer, { files: async () => row, maxFiles: 2 });
    await settle();
    expect(opened.at(-1)).toEqual(['0', '1'].map((i) => `https://example.org/${i}.copc.laz`));
    // A tile east: tile 2 as near as tile 0 now, 0 stays open
    map.camera.center = [2.365, 48.85];
    map.stop();
    await settle();
    expect(opened.at(-1)).toEqual(['1', '0'].map((i) => `https://example.org/${i}.copc.laz`));
    // Far east: those behind closed
    map.camera.center = [2.395, 48.85];
    map.stop();
    await settle();
    expect(opened.at(-1)).toEqual(['4', '3'].map((i) => `https://example.org/${i}.copc.laz`));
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

  test('the vector tiles of the tiles near the center: their COPC files and boxes, each file once', async () => {
    const asked: string[] = [];
    // Tile 12/2074/1408 (Paris): a file in it, another cut by its right edge and found in the next tile too
    const tiles: Record<string, Uint8Array> = {
      '12/2074/1408': boxesTile('nuage_dalle', [
        { properties: { url: 'https://data.geopf.fr/a.copc.laz' }, box: [1024, 1024, 2048, 2048] },
        { properties: { url: 'https://data.geopf.fr/b.copc.laz' }, box: [3072, 0, 4096, 1024] },
        // No file: left out
        { properties: { name: 'none' }, box: [0, 0, 512, 512] },
      ]),
      '12/2075/1408': boxesTile('nuage_dalle', [
        { properties: { url: 'https://data.geopf.fr/b.copc.laz' }, box: [0, 0, 1024, 1024] },
      ]),
    };

    globalThis.fetch = (async (input: string) => {
      asked.push(input);

      const key = /produit\/(\d+\/\d+\/\d+)\.pbf$/.exec(input)?.[1] ?? '';
      const body = tiles[key];

      return body ? new Response(new Blob([new Uint8Array(body)])) : new Response('', { status: 404 });
    }) as unknown as typeof fetch;

    // The tiles' corners: x 2074/4096 of the world, y 1408/4096
    const lon = (x: number) => (x / 4096) * 360 - 180;
    const lat = (y: number) => (Math.atan(Math.sinh(Math.PI * (1 - (2 * y) / 4096))) * 180) / Math.PI;
    const files = await lidarHdFiles([0, 40, 10, 50], {
      center: [lon(2075), lat(1408.5)],
      signal: new AbortController().signal,
    });
    const byUrl = Object.fromEntries(files.map((f) => [f.url, f.bbox]));

    expect(Object.keys(byUrl).sort()).toEqual(['https://data.geopf.fr/a.copc.laz', 'https://data.geopf.fr/b.copc.laz']);
    expect(byUrl['https://data.geopf.fr/a.copc.laz']?.map((v) => Number(v.toFixed(6)))).toEqual(
      [lon(2074.25), lat(2 * 704.25), lon(2074.5), lat(1408.25)].map((v) => Number(v.toFixed(6))),
    );
    // Its two parts put together
    expect(byUrl['https://data.geopf.fr/b.copc.laz']?.map((v) => Number(v.toFixed(6)))).toEqual(
      [lon(2074.75), lat(1408.25), lon(2075.25), lat(1408)].map((v) => Number(v.toFixed(6))),
    );
    // The layer cartes.gouv.fr shows, at zoom 12, within 4 km of the center (tiles of 4 to 5 km: nine at most)
    expect(
      asked.every((url) =>
        url.startsWith('https://data.geopf.fr/tms/1.0.0/IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit/12/'),
      ),
    ).toBe(true);
    expect(asked.length).toBeLessThanOrEqual(9);

    // Kept decoded: the same view asks for nothing more
    const before = asked.length;

    await lidarHdFiles([0, 40, 10, 50], { center: [lon(2075), lat(1408.5)], signal: new AbortController().signal });
    expect(asked.length).toBe(before);
    // A view away from the center: nothing asked
    expect(
      await lidarHdFiles([10, 40, 11, 41], { center: [2.35, 48.86], signal: new AbortController().signal }),
    ).toEqual([]);
  });

  test('a lookup aborted meanwhile gives nothing', async () => {
    globalThis.fetch = (async () => new Response('', { status: 404 })) as unknown as typeof fetch;

    const controller = new AbortController();
    const lookup = lidarHdFiles([0, 40, 10, 50], { center: [5, 45], signal: controller.signal });

    controller.abort();
    await expect(lookup).rejects.toThrow();
  });
});

describe('vpcFiles', () => {
  const original = globalThis.fetch;
  const view = { center: [2.35, 48.85] as LonLat, signal: new AbortController().signal };
  /** Two files side by side, as PDAL wrench writes them (boxes of six), and an item without a box */
  const vpc = {
    type: 'FeatureCollection' as const,
    features: [
      { bbox: [2.33, 48.85, 20, 2.34, 48.86, 90], assets: { data: { href: 'west.copc.laz' } } },
      { bbox: [2.34, 48.85, 2.35, 48.86], assets: { points: { href: 'https://example.org/east.copc.laz' } } },
      { assets: { data: { href: 'none.copc.laz' } } },
    ],
  };

  afterEach(() => {
    globalThis.fetch = original;
  });

  test('the files over the view, their URLs against the VPC, read once', async () => {
    const asked: string[] = [];

    globalThis.fetch = (async (input: string) => {
      asked.push(input);

      return Response.json(vpc);
    }) as unknown as typeof fetch;

    const files = vpcFiles('https://example.org/survey/all.vpc');

    expect(await files([2.3, 48.8, 2.4, 48.9], view)).toEqual([
      { url: 'https://example.org/survey/west.copc.laz', bbox: [2.33, 48.85, 2.34, 48.86] },
      { url: 'https://example.org/east.copc.laz', bbox: [2.34, 48.85, 2.35, 48.86] },
    ]);
    expect((await files([2.345, 48.8, 2.4, 48.9], view)).map((file) => file.url)).toEqual([
      'https://example.org/east.copc.laz',
    ]);
    expect(await files([3, 48.8, 4, 48.9], view)).toEqual([]);
    expect(asked).toEqual(['https://example.org/survey/all.vpc']);
  });

  test('a VPC given itself; one whose reading failed asked again', async () => {
    expect((await vpcFiles(vpc)([2.3, 48.8, 2.4, 48.9], view)).map((file) => file.url)).toEqual([
      'west.copc.laz',
      'https://example.org/east.copc.laz',
    ]);

    const answers = [new Response('', { status: 503 }), Response.json(vpc)];

    globalThis.fetch = (async () => answers.shift()) as unknown as typeof fetch;

    const files = vpcFiles('https://example.org/all.vpc');

    await expect(files([2.3, 48.8, 2.4, 48.9], view)).rejects.toThrow('HTTP 503');
    expect(await files([2.3, 48.8, 2.4, 48.9], view)).toHaveLength(2);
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
