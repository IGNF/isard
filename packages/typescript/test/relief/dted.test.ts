/** DTED cells: their header and posts read, heights between the posts, the engine's tiles sampled from them */
import { describe, expect, test } from 'bun:test';
import { dtedHeight, parseDted } from '../../src/relief/dted.ts';
import { dtedMaxZoom, dtedTile, isDted } from '../../src/relief/dted-relief.ts';
import { bodySettings, type TerrainLoaders, terrainSettings } from '../../src/settings.ts';

/** A cell of `columns` × `rows` posts from `west`, `south`, `interval` tenths of seconds apart; its heights by column
 * (west to east), each from south to north, null for none */
const cell = (west: string, south: string, interval: number, heights: (number | null)[][]): ArrayBuffer => {
  const rows = heights[0]?.length ?? 0;
  const ascii = (s: string, length: number) =>
    Array.from(s.padEnd(length, ' ').slice(0, length), (c) => c.charCodeAt(0));
  const uhl = ascii(
    `UHL1${west}${south}${String(interval).padStart(4, '0')}${String(interval).padStart(4, '0')}NA  U  ${' '.repeat(12)}${String(heights.length).padStart(4, '0')}${String(rows).padStart(4, '0')}0`,
    80,
  );
  const records = heights.flatMap((column, c) => [
    0xaa,
    0,
    0,
    c,
    0,
    c,
    0,
    0,
    ...column.flatMap((h) => {
      const magnitude = h !== null && h < 0 ? 0x8000 | -h : h;
      const raw = magnitude ?? 0xffff;

      return [raw >> 8, raw & 255];
    }),
    0,
    0,
    0,
    0,
  ]);

  return Uint8Array.from([...uhl, ...ascii('DSI', 648), ...ascii('ACC', 2700), ...records]).buffer;
};

describe('DTED', () => {
  test('its origin, intervals and posts; signed magnitudes, voids', () => {
    const read = parseDted(
      cell('0060000E', '0450000N', 9000, [
        [100, 200, null],
        [-5, 400, 500],
        [600, 700, 800],
      ]),
    );

    expect(read).toMatchObject({ west: 6, south: 45, lonInterval: 0.25, latInterval: 0.25, columns: 3, rows: 3 });
    expect(Array.from(read.heights)).toEqual([100, 200, Number.NaN, -5, 400, 500, 600, 700, 800]);
    // West and south negative
    expect(
      parseDted(
        cell('0730000W', '0120000S', 9000, [
          [1, 2],
          [3, 4],
        ]),
      ),
    ).toMatchObject({ west: -73, south: -12 });
    expect(() => parseDted(new ArrayBuffer(100))).toThrow();
  });

  test('heights between the posts, none off the cell or by a void', () => {
    const read = parseDted(
      cell('0060000E', '0450000N', 9000, [
        [100, 200, null],
        [300, 400, 500],
        [600, 700, 800],
      ]),
    );

    expect(dtedHeight(read, 6, 45)).toBe(100);
    expect(dtedHeight(read, 6.125, 45.125)).toBeCloseTo(250, 6);
    expect(dtedHeight(read, 6.5, 45.5)).toBe(800);
    expect(dtedHeight(read, 5.9, 45.25)).toBeNaN();
    expect(dtedHeight(read, 6.125, 45.375)).toBeNaN();
  });

  test("the engine's tiles: heights at their pixels' centers within the cell, NaN beyond, none away from it", () => {
    const read = parseDted(
      cell('0060000E', '0450000N', 9000, [
        [1000, 2000],
        [1000, 2000],
      ]),
    );
    // Zoom 8: the tile holding 6.1° E, 45.1° N reaches beyond the cell's quarter of a degree
    const n = 2 ** 8;
    const x = Math.floor(((6.1 + 180) / 360) * n);
    const y = Math.floor(((1 - Math.log(Math.tan(Math.PI / 4 + (45.1 * Math.PI) / 360)) / Math.PI) / 2) * n);
    const tile = dtedTile(read, 8, x, y);
    const values = Array.from(tile ?? []);

    expect(tile).toHaveLength(256 * 256);
    expect(values.filter(Number.isFinite).every((v) => v >= 1000 && v <= 2000)).toBe(true);
    expect(values.some(Number.isNaN)).toBe(true);
    expect(values.some(Number.isFinite)).toBe(true);
    expect(dtedTile(read, 8, 0, 0)).toBeNull();
    expect(isDted('https://example.org/n45e006.dt2?x=1')).toBe(true);
    expect(isDted('cell.tif')).toBe(false);
    expect(dtedMaxZoom('n45e006.dt1')).toBe(11);
  });

  test('a relief of a DTED URL, or of a file by its format; its credits given', () => {
    const loaders: TerrainLoaders = {
      terrainLoader: () => async () => null,
      cogTerrainLoader: () => async () => null,
    };
    const earth = bodySettings('earth');
    const single = terrainSettings({ url: 'cells/n45e006.dt2' }, 'earth', earth, loaders);
    const dropped = terrainSettings(
      { url: 'blob:https://example.org/1', format: 'dted', attribution: 'Copernicus' },
      'earth',
      earth,
      loaders,
    );

    expect(single).toMatchObject({ url: 'cells/n45e006.dt2', maxZoom: 13, geoid: false, attributions: [] });
    expect(typeof single?.loader).toBe('function');
    expect(dropped).toMatchObject({ maxZoom: 13, attributions: ['Copernicus'] });
    expect(
      terrainSettings(
        { sources: [{ model: 'terrain-tiles' }, { url: 'n45e006.dt1', attribution: 'Copernicus' }] },
        'earth',
        earth,
        loaders,
      )?.attributions,
    ).toContain('Copernicus');
  });
});
