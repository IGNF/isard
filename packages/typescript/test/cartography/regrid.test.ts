/** Vector tiles in another grid redrawn as Web Mercator tiles (`regrid.ts`): source tiles made by hand */
import { describe, expect, test } from 'bun:test';
import { equirectangularGrid } from '../../src/cartography/grid.ts';
import { regriddedTile, regridTiles } from '../../src/cartography/regrid.ts';
import type { TileFeature, TileLayer } from '../../src/data/mvt.ts';
import { mercatorX, mercatorY } from '../../src/util/geo.ts';

const EXTENT = 4096;
/** Longitudes and latitudes, levels 0 to 5 (`WorldCRS84Quad`), its tiles at `t/{z}/{y}/{x}` */
const grid = equirectangularGrid(0, 5);
const url = regridTiles('t/{z}/{y}/{x}', grid);
const POINT = [100, 40] as const;

/** A source tile: a polygon over all of it, a line across it along its middle, the point `POINT` where it lies in it */
const sourceTile = (asked: string[]) => async (tile: string) => {
  asked.push(tile);

  const [z = 0, row = 0, col = 0] = tile.split('/').slice(1).map(Number);
  const span = 180 / 2 ** z;
  const [px, py] = [((POINT[0] + 180) / span - col) * EXTENT, ((90 - POINT[1]) / span - row) * EXTENT];
  const square = Int32Array.of(0, 0, EXTENT, 0, EXTENT, EXTENT, 0, EXTENT);
  const features: TileFeature[] = [
    { type: 3, properties: { kind: 'land' }, geometry: [square] },
    { type: 2, properties: { kind: 'road' }, geometry: [Int32Array.of(-64, EXTENT / 2, EXTENT + 64, EXTENT / 2)] },
  ];

  if (px >= 0 && px < EXTENT && py >= 0 && py < EXTENT) {
    features.push({ type: 1, properties: { kind: 'town' }, geometry: [Int32Array.of(px, py)] });
  }

  return new Map<string, TileLayer>([['l', { extent: EXTENT, features, bytes: 0 }]]);
};

/** A Mercator tile made, the URL one of a source in another grid */
const made = (url: string, fetch: ReturnType<typeof sourceTile>) => {
  const tile = regriddedTile(url, fetch);

  if (tile === false) throw new Error(`${url}: not a source in another grid`);

  return tile;
};

const at = (z: number, x: number, y: number) =>
  url.replace('{z}', String(z)).replace('{x}', String(x)).replace('{y}', String(y));

describe('regriddedTile', () => {
  test('another URL is not one', () => {
    expect(regriddedTile('https://example.org/1/2/3.pbf', sourceTile([]))).toBe(false);
  });

  test('a Mercator tile from the source tiles of about its size, each point where it lies', async () => {
    const asked: string[] = [];
    const z = 4;
    const n = 2 ** z;
    const [mx, my] = [mercatorX(POINT[0]) * n, mercatorY(POINT[1]) * n];
    const [x, y] = [Math.floor(mx), Math.floor(my)];
    const layers = await made(at(z, x, y), sourceTile(asked));
    const features = layers?.get('l')?.features ?? [];

    // Tile 12/6 of level 4: 90° to 112.5° east, 21.9° to 41° north; source level 3 or 4, a few tiles
    expect([x, y]).toEqual([12, 6]);
    expect(asked.length).toBeGreaterThan(0);
    expect(asked.length).toBeLessThanOrEqual(16);
    expect(asked.every((a) => /^t\/[34]\//.test(a))).toBe(true);
    expect(layers?.get('l')?.extent).toBe(EXTENT);

    // The point once, where it lies
    const towns = features.filter((f) => f.properties.kind === 'town');
    const [qx = 0, qy = 0] = Array.from(towns[0]?.geometry[0] ?? []);

    expect(towns).toHaveLength(1);
    expect(Math.abs(qx - (mx - x) * EXTENT)).toBeLessThan(2);
    expect(Math.abs(qy - (my - y) * EXTENT)).toBeLessThan(2);

    // The land covers the tile and its buffer, cut from each source tile
    const land = features.filter((f) => f.properties.kind === 'land');
    const xs = land.flatMap((f) => f.geometry.flatMap((r) => Array.from(r).filter((_, k) => k % 2 === 0)));

    expect(Math.min(...xs)).toBe(-128);
    expect(Math.max(...xs)).toBe(EXTENT + 128);
  });

  test('lines cut to their source tile, then to the Mercator tile and its buffer', async () => {
    const layers = await made(at(2, 3, 1), sourceTile([]));
    const roads = layers?.get('l')?.features.filter((f) => f.properties.kind === 'road') ?? [];
    const xs = roads.flatMap((f) => f.geometry.flatMap((r) => Array.from(r).filter((_, k) => k % 2 === 0)));

    expect(roads.length).toBeGreaterThan(0);
    expect(Math.min(...xs)).toBeGreaterThanOrEqual(-128);
    expect(Math.max(...xs)).toBeLessThanOrEqual(EXTENT + 128);
  });

  test('nothing outside the bounds of the grid', async () => {
    const bounded = regridTiles('t/{z}/{y}/{x}', { ...grid, bounds: [0, 0, 10, 10] });
    const asked: string[] = [];
    const tile = made(bounded.replace('{z}/{x}/{y}', '3/0/0'), sourceTile(asked));

    expect(await tile).toBeUndefined();
    expect(asked).toEqual([]);
  });
});
