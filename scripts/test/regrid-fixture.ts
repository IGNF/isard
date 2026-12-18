/**
 * Records the characterization fixture of the vector tiles of another grid (`tests/fixtures/regrid.json`): for real
 * grids (Lambert-93 as the Géoplateforme tiles it, with and without limits, the polar grid of EPSG:3413,
 * WorldCRS84Quad, the German surveys' `AdV_25832` of the `ogc-grid` example) and some Mercator tiles of each, the
 * source tiles the former TypeScript code asked for (`packages/typescript/src/cartography/regrid.ts`, deleted when
 * `isard_layers::vector_tiles::regrid` replaced it) and the tile it made of them, every source tile holding the same
 * features (`sourceLayers` below, written in the fixture).
 *
 * The former code is no longer in the repository: the script takes a checkout that still has it, built
 * (`git worktree add <folder> 71f4b84e`, then `bun run build` there, or the generated `src/wasm/` and `*.api.ts`
 * copied in):
 *
 *   bun scripts/test/regrid-fixture.ts <folder>
 *
 * Read by `crates/domain/layers/tests/regrid.rs`, which says how close the Rust code must be and why. The first three
 * grids are those of `tests/fixtures/reprojection-plans.json`.
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

/** A matrix and a grid as both the former code (`TileGrid`) and the Rust one (`TileMatrixSet`) read them */
interface Matrix {
  id: string;
  resolution: number;
  origin: [number, number];
  tileWidth: number;
  tileHeight: number;
  matrixWidth?: number;
  matrixHeight?: number;
  limits?: [number, number, number, number];
}

interface Grid {
  crs: string;
  matrices: Matrix[];
  bounds?: [number, number, number, number];
}

/** A grid as `reprojection-plans.json` holds it: the fields a page may leave out */
interface RecordedGrid {
  name: string;
  grid: {
    crs: string;
    matrices?: (Omit<Partial<Matrix>, 'id'> & { id?: string | number; resolution: number; origin: [number, number] })[];
    bounds?: [number, number, number, number];
  };
}

/** A feature of a source tile or of a tile made: its geometry type (1 points, 2 lines, 3 polygons), its properties,
 * its point lists (x, y, x, y…); its id in a source tile (the former code dropped it, the Rust one keeps it) */
interface Feature {
  id?: number;
  type: 1 | 2 | 3;
  properties: Record<string, string | number>;
  geometry: number[][];
}

/** What the script uses of the former code */
interface Former {
  regridTiles: (tiles: string, grid: Grid) => string;
  regriddedTile: (
    url: string,
    fetch: (url: string) => Promise<Map<string, { extent: number; features: unknown[]; bytes: number }> | undefined>,
  ) => Promise<Map<string, { extent: number; features: Feature[] }> | undefined> | false;
}

const root = join(import.meta.dir, '../..');
const [checkout] = process.argv.slice(2);

if (!checkout) throw new Error('usage: bun scripts/test/regrid-fixture.ts <a checkout of 71f4b84e, built>');

const former: Former = await import(join(checkout, 'packages/typescript/src/cartography/regrid.ts'));
const EXTENT = 4096;
const TILES = 'https://s/{z}/{y}/{x}.pbf';

/** The features of every source tile: a polygon over all of it and one past two of its edges, a line across it past
 * its edges and one inside, points every quarter of it (those on its far edges are its neighbours') */
const sourceLayers: { name: string; features: Feature[] }[] = [
  {
    name: 'land',
    features: [
      { id: 1, type: 3, properties: { kind: 'land' }, geometry: [[0, 0, EXTENT, 0, EXTENT, EXTENT, 0, EXTENT]] },
      { id: 2, type: 3, properties: { kind: 'park' }, geometry: [[-100, 1000, 2000, -100, 5000, 3000, 1500, 3500]] },
    ],
  },
  {
    name: 'roads',
    features: [
      { id: 3, type: 2, properties: { kind: 'road' }, geometry: [[-64, 2048, EXTENT + 64, 2048]] },
      { id: 4, type: 2, properties: { kind: 'track' }, geometry: [[100, 100, 1800, 2500, 4000, 3900]] },
    ],
  },
  {
    name: 'places',
    features: Array.from({ length: 25 }, (_, n) => ({
      id: 100 + n,
      type: 1 as const,
      properties: { kind: 'town', n },
      geometry: [[(n % 5) * 1024, Math.floor(n / 5) * 1024]],
    })),
  },
];

const recorded: { grids: RecordedGrid[] } = JSON.parse(
  readFileSync(join(root, 'tests/fixtures/reprojection-plans.json'), 'utf8'),
);

/** A grid of `reprojection-plans.json`, its matrices completed */
const recordedGrid = (name: string): Grid => {
  const found = recorded.grids.find((g) => g.name === name);

  if (!found) throw new Error(`no grid ${name} in reprojection-plans.json`);

  return {
    crs: found.grid.crs,
    matrices: (found.grid.matrices ?? []).map((m, index) => ({
      ...m,
      id: String(m.id ?? index),
      tileWidth: m.tileWidth ?? 256,
      tileHeight: m.tileHeight ?? 256,
    })),
    ...(found.grid.bounds ? { bounds: found.grid.bounds } : {}),
  };
};

/** The German surveys' tiling in ETRS89 / UTM zone 32N, as https://ogc-api.nrw.de/lika/v1/tileMatrixSets/AdV_25832
 * gives it: 15 levels from one tile, each twice finer */
const adv25832: Grid = {
  crs: 'EPSG:25832',
  matrices: Array.from({ length: 15 }, (_, level) => ({
    id: String(level),
    resolution: 4891.96981025127 / 2 ** level,
    origin: [-46133.17, 6301219.54],
    tileWidth: 256,
    tileHeight: 256,
    matrixWidth: 2 ** level,
    matrixHeight: 2 ** level,
  })),
};

const grids: Record<string, Grid> = {
  lambert93: recordedGrid('lambert93'),
  'lambert93-limited': recordedGrid('lambert93-limited'),
  polar: recordedGrid('polar'),
  WorldCRS84Quad: recordedGrid('equirectangular'),
  AdV_25832: adv25832,
};

/** The Mercator tile of level `z` a longitude and a latitude lie in */
const tileAt = (z: number, lon: number, lat: number): [number, number, number] => {
  const sine = Math.sin((lat * Math.PI) / 180);
  const y = 0.5 - Math.log((1 + sine) / (1 - sine)) / (4 * Math.PI);

  return [z, Math.floor(((lon + 180) / 360) * 2 ** z), Math.floor(y * 2 ** z)];
};

const PARIS = [2.35, 48.85] as const;
const COLOGNE = [6.962, 50.938] as const;
const cases: { name: string; grid: string; tile: [number, number, number] }[] = [
  { name: 'Lambert-93, Paris at level 8', grid: 'lambert93', tile: tileAt(8, ...PARIS) },
  { name: 'Lambert-93, Paris at level 12', grid: 'lambert93', tile: tileAt(12, ...PARIS) },
  { name: 'Lambert-93, Paris at level 16', grid: 'lambert93', tile: tileAt(16, ...PARIS) },
  { name: 'Lambert-93, all of France in one tile', grid: 'lambert93', tile: tileAt(4, ...PARIS) },
  { name: 'Lambert-93, a tile outside its bounds', grid: 'lambert93', tile: tileAt(8, -74, 40.7) },
  { name: 'Lambert-93 with limits, Paris at level 10', grid: 'lambert93-limited', tile: tileAt(10, ...PARIS) },
  { name: 'Lambert-93 with limits, Brest at level 10', grid: 'lambert93-limited', tile: tileAt(10, -4.49, 48.39) },
  { name: 'polar, Greenland at level 3', grid: 'polar', tile: tileAt(3, -40, 72) },
  { name: 'polar, Svalbard at level 6', grid: 'polar', tile: tileAt(6, 16, 78.2) },
  { name: 'polar, a tile south of its bounds', grid: 'polar', tile: tileAt(3, -40, -10) },
  { name: 'WorldCRS84Quad, the world', grid: 'WorldCRS84Quad', tile: [0, 0, 0] },
  { name: 'WorldCRS84Quad, level 2', grid: 'WorldCRS84Quad', tile: [2, 3, 1] },
  { name: 'WorldCRS84Quad, level 4', grid: 'WorldCRS84Quad', tile: [4, 12, 6] },
  { name: 'AdV_25832, Cologne at level 11', grid: 'AdV_25832', tile: tileAt(11, ...COLOGNE) },
  { name: 'AdV_25832, Cologne at level 15 (the ogc-grid example)', grid: 'AdV_25832', tile: tileAt(15, ...COLOGNE) },
  { name: 'AdV_25832, a tile off its matrices', grid: 'AdV_25832', tile: tileAt(8, -30, 60) },
];

const source = new Map(
  sourceLayers.map(({ name, features }) => [
    name,
    {
      extent: EXTENT,
      bytes: 0,
      features: features.map(({ type, properties, geometry }) => ({
        type,
        properties,
        geometry: geometry.map((points) => Int32Array.from(points)),
      })),
    },
  ]),
);

const made = await Promise.all(
  cases.map(async ({ name, grid, tile: [z, x, y] }) => {
    const template = former.regridTiles(TILES, grids[grid] ?? adv25832);
    const asked: string[] = [];
    const tile = await former.regriddedTile(
      template.replace('{z}', String(z)).replace('{x}', String(x)).replace('{y}', String(y)),
      (url) => {
        asked.push(url);

        return Promise.resolve(source);
      },
    );

    if (tile === false) throw new Error(`${name}: not a source in another grid`);

    return {
      name,
      grid,
      tile: [z, x, y],
      asked,
      layers: [...(tile ?? [])].map(([layer, { extent, features }]) => ({
        name: layer,
        extent,
        features: features.map(({ type, properties, geometry }) => ({
          type,
          properties,
          geometry: geometry.map((points) => Array.from(points)),
        })),
      })),
    };
  }),
);

writeFileSync(
  join(root, 'tests/fixtures/regrid.json'),
  `${JSON.stringify({
    recorded: 'packages/typescript/src/cartography/regrid.ts (TypeScript) at 71f4b84e, before slice 13.5',
    tiles: TILES,
    sourceExtent: EXTENT,
    sourceLayers,
    grids,
    cases: made,
  })}\n`,
);
console.log(made.map((c) => `${c.name}: ${c.asked.length} source tiles, ${c.layers.length} layers`).join('\n'));
