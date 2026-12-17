/** Cloud-Optimized GeoTIFF: the head read by range requests, the tiles decoded, the grid, the relief's values */
import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { lzw, resampleValues, rgbaOf, tileSamples, valuesOf, valuesResampler } from '../../src/cartography/cog.ts';
import { cogGrid, cogRasterLoader, cogTerrainLoader, isCog } from '../../src/cartography/cogloader.ts';
import { planTile } from '../../src/cartography/grid.ts';
import { type Cog, readCog } from '../../src/cartography/tiff.ts';
import { latitude, longitude } from '../../src/util/geo.ts';

/** The fixtures (made by GDAL): 300 × 200 pixels in tiles of 128, an overview each. `rgb-*`: red the column, green
 * the row, blue their sum (bytes, Lambert-93, 10 m); `dem-*`: the column plus 500 times the row plus 0.25 (floats,
 * no data -9999 in the first 10 × 10, longitudes and latitudes from 6° E, 46° N, 0.001° by 0.0005°); `int16-big`: the
 * column less 3 times the row (big-endian BigTIFF, UTM 31N, 20 m) */
const FIXTURES = join(import.meta.dir, 'fixtures/cog');
const files: Record<string, Uint8Array> = Object.fromEntries(
  ['rgb-lzw', 'rgb-jpeg', 'dem-deflate', 'dem-point', 'int16-big'].map((name) => [
    `https://example.org/${name}.tif`,
    new Uint8Array(readFileSync(join(FIXTURES, `${name}.tif`))),
  ]),
);

const original = globalThis.fetch;
/** The ranges asked for, by URL */
const asked: string[] = [];

beforeEach(() => {
  asked.length = 0;
  globalThis.fetch = (async (input: string, init?: RequestInit) => {
    const file = files[String(input)];

    if (!file) return new Response('', { status: 404 });

    const range = /bytes=(\d+)-(\d+)/.exec(new Headers(init?.headers).get('Range') ?? '');

    asked.push(`${input} ${range?.[1]}-${range?.[2]}`);

    return range
      ? new Response(file.slice(Number(range[1]), Number(range[2]) + 1), { status: 206 })
      : new Response(file.slice());
  }) as unknown as typeof fetch;
});
afterEach(() => {
  globalThis.fetch = original;
});

/** The first sample of pixel (`col`, `row`) of the full image, from the tile it is in */
const pixel = async (cog: Cog, col: number, row: number, sample = 0): Promise<number | undefined> => {
  const [level] = cog.levels;

  if (!level) return undefined;

  const across = Math.ceil(level.width / level.tileWidth);
  const index = Math.floor(row / level.tileHeight) * across + Math.floor(col / level.tileWidth);
  const samples = await tileSamples(
    {
      url: cog.url,
      x: 0,
      y: 0,
      w: level.tileWidth,
      h: level.tileHeight,
      range: [level.offsets[index] ?? 0, level.counts[index] ?? 0],
    },
    cog.decoding,
  );
  const at = (row % level.tileHeight) * level.tileWidth + (col % level.tileWidth);

  return samples?.[at * cog.decoding.samples + sample];
};

describe('the head of a COG', () => {
  test('its levels, decoding, CRS and place, from the first bytes only', async () => {
    const cog = await readCog('https://example.org/rgb-lzw.tif');

    expect(cog.levels.map((l) => [l.width, l.height, l.tileWidth, l.offsets.length])).toEqual([
      [300, 200, 128, 6],
      [150, 100, 128, 2],
    ]);
    expect(cog.decoding).toMatchObject({ compression: 5, predictor: 2, bits: 8, format: 'uint', samples: 3 });
    expect(cog.epsg).toBe(2154);
    expect(cog.origin).toEqual([650000, 6865000]);
    expect(cog.resolution).toEqual([10, 10]);
    expect(asked).toEqual(['https://example.org/rgb-lzw.tif 0-65535']);
  });

  test('floats with their no data; a pixel-is-point grid moved half a pixel; a big-endian BigTIFF', async () => {
    const dem = await readCog('https://example.org/dem-deflate.tif');

    expect(dem.decoding).toMatchObject({ compression: 8, predictor: 3, bits: 32, format: 'float', nodata: -9999 });
    expect(dem.epsg).toBe(4326);
    expect(dem.resolution).toEqual([0.001, 0.0005]);

    const point = await readCog('https://example.org/dem-point.tif');

    expect(point.origin.map((v) => Number(v.toFixed(9)))).toEqual([6, 46]);

    const big = await readCog('https://example.org/int16-big.tif');

    expect(big.decoding).toMatchObject({ little: false, bits: 16, format: 'int', predictor: 2 });
    expect(big.epsg).toBe(32631);
  });

  test('JPEG: its tables kept for its tiles; not a TIFF, an error', async () => {
    const jpeg = await readCog('https://example.org/rgb-jpeg.tif');

    expect(jpeg.decoding.compression).toBe(7);
    expect([...(jpeg.decoding.jpegTables ?? []).slice(0, 2)]).toEqual([0xff, 0xd8]);
    files['https://example.org/no.tif'] = new TextEncoder().encode('<html>no</html>'.padEnd(64));
    await expect(readCog('https://example.org/no.tif')).rejects.toThrow('is no TIFF');
  });
});

describe('the tiles of a COG', () => {
  test('LZW with the horizontal predictor: the bytes as written', async () => {
    const cog = await readCog('https://example.org/rgb-lzw.tif');

    expect(await pixel(cog, 0, 0)).toBe(0);
    expect(await Promise.all([0, 1, 2].map((s) => pixel(cog, 290, 150, s)))).toEqual([
      290 % 256,
      150,
      (290 + 150) % 256,
    ]);
  });

  test('Deflate with the floating point predictor; Deflate of big-endian integers', async () => {
    const dem = await readCog('https://example.org/dem-deflate.tif');

    expect(await pixel(dem, 0, 0)).toBe(-9999);
    expect(await pixel(dem, 299, 199)).toBe(299 + 500 * 199 + 0.25);
    expect(await pixel(dem, 140, 7)).toBe(140 + 3500 + 0.25);

    const big = await readCog('https://example.org/int16-big.tif');

    expect(await pixel(big, 5, 100)).toBe(5 - 300);
    expect(await pixel(big, 290, 10)).toBe(260);
  });

  test('to colors: RGB as it is, no data transparent; one sample through a ramp', () => {
    const d = {
      compression: 1,
      predictor: 1,
      bits: 8,
      format: 'uint' as const,
      samples: 3,
      photometric: 2,
      little: true,
    };

    expect([...rgbaOf(Uint8Array.of(10, 20, 30, 0, 0, 0), 2, { ...d, nodata: 0 })]).toEqual([
      10, 20, 30, 255, 0, 0, 0, 0,
    ]);

    const ramp = new Uint8Array(1024).map((_, i) => (i % 4 === 3 ? 255 : Math.floor(i / 4)));
    const grey = { ...d, samples: 1, photometric: 1, colors: { rgba: ramp, min: 100, max: 200 }, nodata: -1 };

    expect([...rgbaOf(Float32Array.of(160, 300, -1), 3, grey)]).toEqual([
      153, 153, 153, 255, 255, 255, 255, 255, 0, 0, 0, 0,
    ]);
    expect([...valuesOf(Float32Array.of(150, -1), 2, grey)]).toEqual([150, Number.NaN]);
  });

  test('LZW: every pixel of every tile, its codes growing to 12 bits', async () => {
    const cog = await readCog('https://example.org/rgb-lzw.tif');
    const [level] = cog.levels;

    if (!level) throw new Error('no level');

    const tiles = await Promise.all(
      level.offsets.map((offset, i) =>
        tileSamples({ url: cog.url, x: 0, y: 0, w: 128, h: 128, range: [offset, level.counts[i] ?? 0] }, cog.decoding),
      ),
    );
    const wrong = tiles.flatMap((samples, i) => {
      const [c0, r0] = [(i % 3) * 128, Math.floor(i / 3) * 128];

      return Array.from({ length: 128 * 128 }, (_, p) => [c0 + (p % 128), r0 + Math.floor(p / 128), p] as const)
        .filter(([col, row]) => col < 300 && row < 200)
        .filter(([col, row, p]) => {
          const rgb = [samples?.[3 * p], samples?.[3 * p + 1], samples?.[3 * p + 2]];

          return rgb.join() !== [col % 256, row % 256, (col + row) % 256].join();
        });
    });

    expect(wrong).toEqual([]);
    expect(lzw(Uint8Array.of(0x80, 0x00, 0x60, 0x10), 1)).toEqual(Uint8Array.of(1));
  });
});

describe('a COG reprojected', () => {
  test('its grid: a tile its file has, a range of it, its part within the image', async () => {
    const grid = cogGrid(await readCog('https://example.org/rgb-lzw.tif'));

    expect([...grid.matrices].reverse().map((m) => [m.id, m.resolution])).toEqual([
      [1, 20],
      [0, 10],
    ]);
    expect(grid.tile?.('0', 2, 1)).toMatchObject({ url: 'https://example.org/rgb-lzw.tif', valid: [44, 72] });
    expect(grid.tile?.('0', 3, 0)).toBeUndefined();
    // Its corners as GDAL projects them (gdaltransform)
    expect(grid.bounds?.map((v) => Number(v.toFixed(3)))).toEqual([2.318, 48.865, 2.359, 48.883]);
  });

  test('the relief: metres of the first sample, sampled at the pixel centers, NaN where none, null outside', async () => {
    const dem = await readCog('https://example.org/dem-deflate.tif');
    const grid = cogGrid(dem);
    // The Mercator tile of zoom 14 over 6.15° E, 45.95° N, inside it; its top-left pixel
    const z = 14;
    const n = 2 ** z;
    const x = Math.floor(((6.15 + 180) / 360) * n);
    const y = Math.floor(((1 - Math.log(Math.tan(Math.PI / 4 + (45.95 * Math.PI) / 360)) / Math.PI) / 2) * n);
    const job = planTile(grid, dem.url, z, x, y, 256);

    expect(job).not.toBeNull();

    const values = await valuesResampler().draw(
      { ...(job as NonNullable<typeof job>), cog: dem.decoding },
      new AbortController().signal,
    );
    const [lon, lat] = [longitude((x + 0.5 / 256) / n), latitude((y + 0.5 / 256) / n)];
    // The value there, bilinear between the pixel centers
    const [c, r] = [(lon - 6) / 0.001 - 0.5, (46 - lat) / 0.0005 - 0.5];

    expect(values?.[0]).toBeCloseTo(c + 500 * r + 0.25, 1);

    const loader = cogTerrainLoader('https://example.org/dem-deflate.tif', undefined);

    expect(await loader(14, 8000, 5861, new AbortController().signal)).toBeNull();
    expect((await loader(z, x, y, new AbortController().signal))?.[0]).toBeCloseTo(c + 500 * r + 0.25, 1);
  });

  test('values between pixels: bilinear over those there only', () => {
    // A 2 × 1 mosaic, a mesh of one cell spanning it: the tile's pixels from its first pixel to its second
    const mesh = Float32Array.of(0.5, 0.5, 1.5, 0.5, 0.5, 0.5, 1.5, 0.5);
    const out = resampleValues(Float32Array.of(10, Number.NaN), 2, 1, mesh, 1, 2);

    expect([...out]).toEqual([10, 10, 10, 10]);
  });

  test('URLs read as COGs; a raster of one: its CRS its own, an error', async () => {
    expect(['a.tif', 'b.TIFF?sig=1', 'c.tif#x'].every(isCog)).toBe(true);
    expect(['a.png', 'tif/{z}/{x}/{y}'].some(isCog)).toBe(false);

    const loader = cogRasterLoader('https://example.org/missing.tif', {}, 256);

    await expect(loader(0, 0, 0, new AbortController().signal)).rejects.toThrow('HTTP 404');
  });
});
