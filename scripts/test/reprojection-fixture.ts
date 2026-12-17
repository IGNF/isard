/**
 * Writes tests/fixtures/reprojection-plans.json, read by isard-layers' tests
 * (crates/domain/layers/tests/reprojection_plans.rs): the plans of Web Mercator tiles and polar caps drawn from sources
 * in other grids (the Géoplateforme's Lambert-93, longitudes and latitudes, a polar stereographic grid, a WMS in
 * Lambert-93), and the zooms of those grids, as the SDK's planner in TypeScript made them (`cartography/grid.ts`, until
 * slice 13.1 moved it to `isard_layers::xyz::reprojection`). The fixture is the former planner's record: this script
 * ran on that commit, and is kept to say how the fixture was made.
 *
 *   bun scripts/test/reprojection-fixture.ts          after `bun run build` (the geodesy module)
 */

import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import {
  equirectangularGrid,
  gridZooms,
  planCap,
  planTile,
  resolveGrid,
  type TileGrid,
} from '../../packages/typescript/src/cartography/grid.ts';
import { lambert93Grid } from '../../packages/typescript/src/cartography/geoplateforme.ts';
import { mercatorX, mercatorY } from '../../packages/typescript/src/util/geo.ts';

const root = join(import.meta.dir, '../..');

/** A grid of the fixture: its name, the grid as `addRaster` takes it, its URL template */
interface Case {
  name: string;
  grid: TileGrid;
  url: string;
}

const LAMBERT93 = lambert93Grid('2154_10cm_6_20', 6, 20);
const LIMITED: TileGrid = {
  ...LAMBERT93,
  matrices: (LAMBERT93.matrices ?? []).map((m) =>
    m.id === 12 ? { ...m, limits: [2, 3, 6, 8] as [number, number, number, number] } : m,
  ),
};
// NSIDC's polar stereographic north, its tiles of 512 pixels from the corner of its square
const POLAR: TileGrid = {
  crs: 'EPSG:3413',
  matrices: Array.from({ length: 7 }, (_, level) => ({
    id: `polar:${level}`,
    resolution: 16384 / 2 ** level,
    origin: [-4194304, 4194304] as [number, number],
    tileWidth: 512,
    tileHeight: 512,
    matrixWidth: 2 ** level,
    matrixHeight: 2 ** level,
  })),
  bounds: [-180, 30, 180, 90],
};
const CASES: Case[] = [
  { name: 'lambert93', grid: LAMBERT93, url: 'https://data.geopf.fr/wmts?TILEMATRIX={z}&TILECOL={x}&TILEROW={y}' },
  { name: 'lambert93-limited', grid: LIMITED, url: 'https://tiles.example/{z}/{x}/{y}.png' },
  { name: 'equirectangular', grid: equirectangularGrid(0, 7), url: 'https://trek.example/{z}/{y}/{x}.jpg' },
  { name: 'polar', grid: POLAR, url: 'https://polar.example/{z}/{x}/{y}.png' },
  {
    name: 'wms-lambert93',
    grid: { crs: 'EPSG:2154', bounds: [-5.5, 41, 10, 51.5] },
    url: 'https://wms.example/?CRS=EPSG:2154&BBOX={bbox}&WIDTH={width}&HEIGHT={height}&Z={z}&X={x}&Y={y}',
  },
];

/** Places asked at levels: a Mercator tile each */
const PLACES: [lon: number, lat: number, levels: number[]][] = [
  [2.3522, 48.8566, [3, 5, 8, 11, 14, 17, 19]],
  [9.15, 42.15, [7, 12]],
  [-4.6, 48.4, [10]],
  [-74, 40.7, [8]],
  [0, 0, [1, 4]],
  [20, 80, [2, 5]],
  [-45, 72, [3, 6]],
];

const tileOf = (lon: number, lat: number, z: number): [number, number, number] => [
  z,
  Math.floor(mercatorX(lon) * 2 ** z),
  Math.floor(mercatorY(lat) * 2 ** z),
];

/** A plan as the fixture writes it: its mesh rounded to 1e-4 pixel (the test's tolerance is 1e-3) */
const written = (job: ReturnType<typeof planTile>) =>
  job && {
    size: job.size,
    width: job.width,
    height: job.height,
    sources: job.sources.map(({ url, x, y, w, h }) => ({ url, x, y, w, h })),
    mesh: Array.from(job.mesh, (v) => (Number.isFinite(v) ? Math.round(v * 1e4) / 1e4 : null)),
  };

const grids = CASES.map(({ name, grid, url }) => {
  const resolved = resolveGrid(grid);
  const tiles = PLACES.flatMap(([lon, lat, levels]) =>
    levels.flatMap((z) =>
      // 512-pixel tiles at the coarser levels too, where a mosaic's size limit is met
      (z <= 8 ? [256, 512] : [256]).map((size) => {
        const tile = tileOf(lon, lat, z);

        return { tile, size, plan: written(planTile(resolved, url, ...tile, size)) };
      }),
    ),
  );
  const caps = ([0, 1] as const).map((pole) => ({ pole, size: 512, plan: written(planCap(resolved, url, pole, 512)) }));

  return { name, grid, url, zooms: gridZooms(resolved), tiles, caps };
});

writeFileSync(
  join(root, 'tests/fixtures/reprojection-plans.json'),
  `${JSON.stringify({ recorded: 'cartography/grid.ts (TypeScript), before slice 13.1', grids })}\n`,
);
console.log(`tests/fixtures/reprojection-plans.json: ${grids.length} grids`);
