/**
 * Writes tests/fixtures/coordinate-grids.json, read by isard-layers' tests (crates/domain/layers/tests/coordinate_grids.rs)
 * and the SDK's (packages/typescript/test/geodesy/contracts.test.ts): what the SDK's TypeScript grids drew on recorded
 * views before their port to Rust (each line's points, each label's place and text, the step, the area of a CRS grid),
 * a characterization: no reference outside isard draws these grids. It runs that TypeScript, so it takes a checkout
 * where it still is (commit d6f364bb3, `git worktree add <folder> d6f364bb3`, then `bun install` and `bun run build`
 * there):
 *
 *   bun scripts/test/coordinate-grids-fixture.ts <that checkout>
 *
 * What was corrected since, the ends of the MGRS lines at their zones' edges, is calculated with PROJ
 * (`fixture-corrections.ts`). Web Mercator's grid over a view that holds the poles, which that TypeScript drew wrong, is
 * tested apart (packages/typescript/test/cartography/coordinate-grids.test.ts).
 */

import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { toZoneEdges } from './fixture-corrections.ts';

const root = join(import.meta.dir, '../..');
const before = process.argv[2];

if (!before) throw new Error('usage: bun scripts/test/coordinate-grids-fixture.ts <a checkout of d6f364bb3, built>');

const { addMgrsGrid } = await import(join(before, 'packages/typescript/src/cartography/mgrs-grid.ts'));
const { addCrsGrid } = await import(join(before, 'packages/typescript/src/cartography/crs-grid.ts'));

type Bounds = [number, number, number, number];
interface Drawn {
  geometry: { coordinates: unknown };
  properties: Record<string, unknown>;
}

/** A map over `bounds`, its layers recording the data they are first given */
const host = (bounds: Bounds, perPixel: number) => {
  const drawn: { lines: Drawn[][]; labels: Drawn[][]; fills: Drawn[][] } = { lines: [], labels: [], fills: [] };
  const layer = (kind: 'lines' | 'labels' | 'fills') => (o: { data: Drawn[] }) => {
    drawn[kind].push(o.data);

    return { setData: () => undefined, remove: () => undefined };
  };

  return {
    map: {
      getBounds: () => bounds,
      metersPerPixel: () => perPixel,
      addLines: layer('lines'),
      addSymbols: layer('labels'),
      addFills: layer('fills'),
      on: () => () => undefined,
    },
    drawn,
  };
};

/** Numbers to the nanodegree, a tenth of a millimetre */
const rounded = (value: unknown): unknown => {
  if (typeof value === 'number') return Math.round(value * 1e9) / 1e9;
  if (Array.isArray(value)) return value.map(rounded);

  return value;
};
const lines = (features: Drawn[] | undefined) =>
  (features ?? []).map((f) => rounded(f.geometry.coordinates) as [lon: number, lat: number][]);
const labels = (features: Drawn[] | undefined) =>
  (features ?? []).map((f) => ({ at: rounded(f.geometry.coordinates), ...f.properties }));

const MGRS_VIEWS: [what: string, bounds: Bounds, perPixel: number][] = [
  ['France, far out: the zones and bands', [-5, 42, 8, 51], 5000],
  ['the Île-de-France: the 100 km squares', [1, 48, 4, 50], 500],
  ['Paris: the 10 km lines', [1.9, 48.6, 2.8, 49.1], 50],
  ['the Eiffel Tower: the 1 km lines', [2.28, 48.85, 2.31, 48.87], 5],
  ['across the 6° E zone edge: 10 km', [5.2, 44.6, 6.8, 45.4], 60],
  ['Sydney, south: 10 km', [150.9, -34.1, 151.5, -33.6], 50],
  ['across the equator: 100 km', [-1, -2, 2, 2], 600],
  ['the world', [-180, -85, 180, 85], 40000],
];
const CRS_VIEWS: [what: string, bounds: Bounds, perPixel: number, options: Record<string, unknown>][] = [
  ['Lambert-93 over Paris', [2.3, 48.83, 2.4, 48.89], 10, {}],
  ['Lambert-93 over France, its step grown', [-5, 42, 8, 51], 10, { labels: false }],
  ['Lambert-93 over the world, kept to its area', [-180, -90, 180, 90], 50000, {}],
  ['Lambert-93 every 100 m, in metres', [2.34, 48.85, 2.345, 48.853], 1, { spacing: 100 }],
  ['Lambert-93 with its footprint', [-6, 41, 11, 52], 3000, { footprint: { color: '#2563eb' } }],
  ['Lambert-93 kept to an extent of its own', [2, 48, 3, 49], 50, { extent: [2.2, 48.5, 2.6, 48.9] }],
  ['the NSIDC polar grid', [-180, 55, 180, 90], 8000, { crs: 'EPSG:3413' }],
  ['the Antilles in UTM 20 N', [-62, 15.8, -60.8, 16.6], 100, { crs: 'EPSG:5490' }],
  ['UTM 31 N over Lyon, every 2 km', [4.7, 45.7, 4.95, 45.82], 15, { crs: 'EPSG:32631', spacing: 2000 }],
];

const mgrs = MGRS_VIEWS.map(([what, bounds, perPixel]) => {
  const { map, drawn } = host(bounds, perPixel);
  const grid = addMgrsGrid(map);

  return {
    what,
    bounds,
    perPixel,
    spacing: grid.spacing,
    // Far out, the zones and bands themselves: nothing to cut
    lines: grid.spacing > 0 ? toZoneEdges(lines(drawn.lines[0])) : lines(drawn.lines[0]),
    labels: labels(drawn.labels[0]),
  };
});
const crs = CRS_VIEWS.map(([what, bounds, perPixel, options]) => {
  const { map, drawn } = host(bounds, perPixel);
  const grid = addCrsGrid(map, options);

  return {
    what,
    bounds,
    perPixel,
    options,
    spacing: grid.spacing,
    area: grid.area ?? null,
    lines: lines(drawn.lines.at(-1)),
    labels: labels(drawn.labels[0]),
    footprint: drawn.fills.length > 0 ? { shade: lines(drawn.fills[0]), edge: lines(drawn.lines[0]) } : null,
  };
});
const GENERATOR =
  "scripts/test/coordinate-grids-fixture.ts: what the SDK's TypeScript grids (cartography/mgrs-grid.ts, crs-grid.ts at d6f364bb3) drew on these views before their port to isard-layers::coordinate_grids: each line's longitudes and latitudes, each label's place and text, the step, the area of the CRS grid. Far out (a step of 0), the MGRS grid now draws the zones of the whole Earth, the same for every view: there the recorded labels must all be among its names; since then, the lines of the MGRS grid go to their zone's edges (calculated with PROJ's cct: scripts/test/fixture-corrections.ts)";

writeFileSync(
  join(root, 'tests/fixtures/coordinate-grids.json'),
  `${JSON.stringify({ generator: GENERATOR, tolerances: { degrees: 1e-8, metres: 1e-6 }, mgrs, crs }, null, 2)}\n`,
);
console.log(`tests/fixtures/coordinate-grids.json: ${mgrs.length} MGRS views, ${crs.length} CRS views`);
