import { afterEach, describe, expect, test } from 'bun:test';
import { composedTerrainLoader, coverage, float32Loader } from '../../src/basemap/composed.ts';
import { latitude, longitude } from '../../src/util/geo.ts';

const PIXELS = 256 * 256;
const signal = new AbortController().signal;

/** A loader of tiles of one altitude, counting its calls */
const flat =
  (height: number, calls: string[] = []) =>
  async (z: number, x: number, y: number) => {
    calls.push(`${z}/${x}/${y}`);

    return new Float32Array(PIXELS).fill(height);
  };

/** The longitude and latitude of a pixel's center in tile z/x/y */
const at = (z: number, x: number, y: number, col: number, row: number): [number, number] => [
  longitude((x + (col + 0.5) / 256) / 2 ** z),
  latitude((y + (row + 0.5) / 256) / 2 ** z),
];

describe('coverage', () => {
  test('everywhere without bounds or mask; none or all of a tile by its bounds', () => {
    expect(coverage({}, 6, 32, 22)).toBe(true);
    expect(coverage({ bounds: [100, 0, 110, 10] }, 6, 32, 22)).toBe(false);
    expect(coverage({ bounds: [-180, -85, 180, 85] }, 6, 32, 22)).toBe(true);
  });

  test('bounds through a tile: its pixels west of the edge only', () => {
    const [edge] = at(8, 128, 90, 100, 0);
    const cover = coverage({ bounds: [-10, -80, edge, 80] }, 8, 128, 90) as Uint8Array;

    expect(cover[100]).toBe(1);
    expect(cover[101]).toBe(0);
    expect(cover[255 * 256 + 50]).toBe(1);
  });

  test('a mask: within its ring, out of its hole', () => {
    const [w, n] = at(10, 512, 360, 20, 20);
    const [e, s] = at(10, 512, 360, 220, 220);
    const [hw, hn] = at(10, 512, 360, 100, 100);
    const [he, hs] = at(10, 512, 360, 150, 150);
    const ring = (a: number, b: number, c: number, d: number) =>
      [
        [a, b],
        [c, b],
        [c, d],
        [a, d],
        [a, b],
      ] as [number, number][];
    const cover = coverage(
      { mask: { type: 'Polygon', coordinates: [ring(w, n, e, s), ring(hw, hn, he, hs)] } },
      10,
      512,
      360,
    ) as Uint8Array;

    expect(cover[10 * 256 + 10]).toBe(0);
    expect(cover[50 * 256 + 50]).toBe(1);
    expect(cover[125 * 256 + 125]).toBe(0);
    expect(cover[200 * 256 + 210]).toBe(1);
    expect(coverage({ mask: { type: 'Polygon', coordinates: [ring(w, n, e, s)] } }, 10, 600, 360)).toBe(false);
  });
});

describe('composedTerrainLoader', () => {
  test('each source over those before it where it has altitudes; add and subtract within their masks', async () => {
    const holes = new Float32Array(PIXELS).fill(800);

    holes.fill(Number.NaN, 0, 256);
    holes.fill(-99_999, 256, 512);

    const [w, n] = at(8, 128, 90, 0, 0);
    const [e, s] = at(8, 128, 90, 255, 128);
    const north = {
      type: 'Polygon' as const,
      coordinates: [
        [
          [w, n],
          [e + 1, n],
          [e + 1, s],
          [w, s],
          [w, n],
        ] as [number, number][],
      ],
    };
    const load = composedTerrainLoader(
      [
        { load: flat(100), maxZoom: 15, mode: 'replace' },
        { load: async () => holes, maxZoom: 15, mode: 'replace' },
        { height: 30, maxZoom: 15, mask: north, mode: 'subtract' },
        { height: 5, maxZoom: 15, mode: 'add' },
      ],
      -1250,
    );
    const out = (await load(8, 128, 90, signal)) as Float32Array;

    // No altitude in the second source there: the first's
    expect(out[0]).toBe(105 - 30);
    expect(out[300]).toBe(105 - 30);
    expect(out[127 * 256]).toBe(805 - 30);
    expect(out[200 * 256]).toBe(805);
  });

  test('a source above with every altitude of a tile: those under it not fetched; with a hole, they are', async () => {
    const calls: string[] = [];
    const holed = new Float32Array(PIXELS).fill(500);

    holed[1000] = -99_999;

    const inland = composedTerrainLoader(
      [
        { load: flat(10, calls), maxZoom: 15, mode: 'replace' },
        { load: flat(500), maxZoom: 15, mode: 'replace' },
      ],
      -1250,
    );

    expect(((await inland(8, 128, 90, signal)) as Float32Array)[0]).toBe(500);
    expect(calls).toEqual([]);

    const coast = composedTerrainLoader(
      [
        { load: flat(10, calls), maxZoom: 15, mode: 'replace' },
        { load: async () => holed, maxZoom: 15, mode: 'replace' },
      ],
      -1250,
    );
    const out = (await coast(8, 128, 90, signal)) as Float32Array;

    expect([out[0], out[1000]]).toEqual([500, 10]);
    expect(calls).toHaveLength(1);
  });

  test('a source out of its bounds is not asked for its tiles; no tile from any source: null', async () => {
    const calls: string[] = [];
    const load = composedTerrainLoader(
      [
        { load: async () => null, maxZoom: 15, mode: 'replace' },
        { load: flat(1, calls), maxZoom: 15, bounds: [100, 0, 110, 10], mode: 'replace' },
      ],
      -1250,
    );

    expect(await load(6, 32, 22, signal)).toBeNull();
    expect(calls).toEqual([]);
  });

  test('finer than its finest level, the part of its tile there, fetched once', async () => {
    const calls: string[] = [];
    const ramp = Float32Array.from({ length: PIXELS }, (_, i) => i % 256);
    const load = composedTerrainLoader(
      [
        {
          load: async (z, x, y) => {
            calls.push(`${z}/${x}/${y}`);

            return ramp;
          },
          maxZoom: 10,
          mode: 'replace',
        },
      ],
      -1250,
    );
    // The east half of the tile of level 10, its columns from 128 to 256
    const east = (await load(11, 2 * 300 + 1, 2 * 400, signal)) as Float32Array;
    const west = (await load(11, 2 * 300, 2 * 400 + 1, signal)) as Float32Array;

    expect(calls).toEqual(['10/300/400']);
    expect(east[0]).toBeCloseTo(127.75);
    expect(east[100]).toBeCloseTo(177.75);
    expect(west[0]).toBe(0);
    expect(west[255]).toBeCloseTo(127.25);
  });
});

describe('float32Loader', () => {
  const real = globalThis.fetch;

  afterEach(() => {
    globalThis.fetch = real;
  });

  test('{bbox} in the Mercator metres of the body; the invalid pixels of a mask NaN; no tile null', async () => {
    const urls: string[] = [];
    const grid = new Float32Array(PIXELS).fill(12);
    const mask = new Uint8Array(PIXELS / 8).fill(0xff);

    mask[0] = 0x7f;
    globalThis.fetch = (async (url: string) => {
      urls.push(url);

      return url.includes('none')
        ? new Response(null, { status: 404 })
        : new Response(new Blob([grid, mask]), { status: 200 });
    }) as typeof fetch;

    const heights = (await float32Loader('https://dem.example/?bbox={bbox}', 1000)(1, 1, 0, signal)) as Float32Array;

    expect(urls[0]).toBe(`https://dem.example/?bbox=0,0,${Math.PI * 1000},${Math.PI * 1000}`);
    expect(heights[0]).toBeNaN();
    expect(heights[1]).toBe(12);
    expect(await float32Loader('https://none.example/{z}/{x}/{y}', 1000)(1, 1, 0, signal)).toBeNull();
  });
});
