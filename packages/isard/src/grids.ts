/**
 * Gridded data: the fields of a weather or ocean model read from their files (GRIB2, classic NetCDF) into grids of
 * longitudes and latitudes, by the grid module (`isard_grid_bg.wasm`) in a worker; the wind's components paired into
 * the fields of a flow layer.
 */

import type { GridDescription } from './grid-module.ts';
import type { FlowField, TimedField } from './layers/flow.ts';

/**
 * A field on a grid of longitudes and latitudes: `width` × `height` values, row after row from north to south, each
 * from west to east (not a number where there is none), whatever the order of the file
 */
export interface Grid {
  /** A GRIB2 parameter's short name (`UGRD`, `VGRD`, `TMP`…), a NetCDF variable's name */
  name: string;
  /** Its CF standard name (`eastward_wind`…), when the file gives one or the parameter is known */
  standardName?: string;
  units?: string;
  /** Its level: kind (`height above ground`, `isobaric`, a NetCDF dimension's name…) and value (metres, pascals…) */
  level?: { kind: string; value: number };
  /** When it is valid (milliseconds since 1970, UTC) */
  time?: number;
  width: number;
  height: number;
  /** The longitudes and latitudes of the corner points: west, south, east, north (degrees) */
  bounds: [west: number, south: number, east: number, north: number];
  values: Float32Array;
}

/** A grid from its description and values */
export const gridOf = (d: GridDescription, values: Float32Array): Grid => {
  const [west = 0, south = 0, east = 0, north = 0] = d.bounds.map((b) => b ?? 0);

  return {
    name: d.name,
    ...(d.standardName ? { standardName: d.standardName } : {}),
    ...(d.units ? { units: d.units } : {}),
    ...(d.level && d.level.value !== null ? { level: { kind: d.level.kind, value: d.level.value } } : {}),
    ...(d.time !== null ? { time: d.time } : {}),
    width: d.width,
    height: d.height,
    bounds: [west, south, east, north],
    values,
  };
};

const EAST = new Set(['eastward_wind', 'eastward_sea_water_velocity', 'UGRD', 'UOGRD', 'u10', 'u', 'uo', 'ugrd']);
const NORTH = new Set(['northward_wind', 'northward_sea_water_velocity', 'VGRD', 'VOGRD', 'v10', 'v', 'vo', 'vgrd']);

/** Whether a grid is a velocity's east (or north) component: by its standard name, else its name */
const isComponent = (g: Grid, names: ReadonlySet<string>, name: string | undefined) =>
  name ? g.name === name : names.has(g.standardName ?? '') || names.has(g.name);

/** A grid's level as a key */
const levelKey = (g: Grid) => (g.level ? `${g.level.kind} ${g.level.value}` : '');

/**
 * The fields of a flow layer from grids: their east and north components (a wind's, a current's: by their standard
 * names `eastward_wind`… or names `UGRD`, `u10`…; `u` and `v` to name them) paired by time and level, at `level` (by
 * default the first one found: a model's 10 m wind), sorted by time
 */
export const windFields = (
  grids: readonly Grid[],
  options: { u?: string; v?: string; level?: { kind: string; value: number } } = {},
): TimedField[] => {
  const easts = grids.filter((g) => isComponent(g, EAST, options.u));
  const first = easts[0];
  const chosen = options.level && `${options.level.kind} ${options.level.value}`;
  const level = chosen ?? (first ? levelKey(first) : '');

  return easts
    .filter((u) => levelKey(u) === level)
    .flatMap((u): TimedField[] => {
      const v = grids.find(
        (g) =>
          isComponent(g, NORTH, options.v) &&
          g.time === u.time &&
          levelKey(g) === level &&
          g.width === u.width &&
          g.height === u.height,
      );

      if (!v) return [];

      const field: FlowField = { width: u.width, height: u.height, u: u.values, v: v.values, bounds: u.bounds };

      return [{ time: u.time ?? 0, field }];
    })
    .sort((a, b) => Number(a.time) - Number(b.time));
};

/** A field's value at a place (bilinear; round the world for a global grid), undefined outside it or where it has none */
const sample = (field: FlowField, lon: number, lat: number): [number, number] | undefined => {
  const { width, height, u, v, bounds } = field;
  const [west, south, east, north] = bounds;
  const step = (east - west) / Math.max(1, width - 1);
  const wraps = Math.abs(east - west + step - 360) < step / 2;
  const fx = wraps ? ((((lon - west) % 360) + 360) % 360) / step : (lon - west) / step;
  const fy = ((north - lat) / (north - south)) * (height - 1);

  if (fy < 0 || fy > height - 1 || fx < 0 || fx > (wraps ? width : width - 1)) return undefined;

  const [x0, y0] = [Math.floor(fx), Math.floor(fy)];
  const [tx, ty] = [fx - x0, fy - y0];
  const column = (c: number) => (wraps ? c % width : Math.min(c, width - 1));
  const at = (grid: FlowField['u'], r: number, c: number) => grid[Math.min(r, height - 1) * width + column(c)] ?? NaN;
  const mix = (grid: FlowField['u']) =>
    (at(grid, y0, x0) * (1 - tx) + at(grid, y0, x0 + 1) * tx) * (1 - ty) +
    (at(grid, y0 + 1, x0) * (1 - tx) + at(grid, y0 + 1, x0 + 1) * tx) * ty;
  const [a, b] = [mix(u), mix(v)];

  return Number.isFinite(a) && Number.isFinite(b) ? [a, b] : undefined;
};

/**
 * A wind at a place and a time (east and north, m/s) from a model's fields (`windFields`): between two of its hours, the
 * mix of the two; undefined outside the fields or where they have none. The wind far away of a city's streets
 * (`vectorTiles().streetWind`), as a clock runs
 */
export const windAt = (
  fields: readonly TimedField[],
  time: Date | number,
  [lon, lat]: [lon: number, lat: number],
): [u: number, v: number] | undefined => {
  const t = Number(time);
  const sorted = [...fields].sort((a, b) => Number(a.time) - Number(b.time));
  const after = sorted.findIndex((f) => Number(f.time) > t);
  const [a, b] =
    after <= 0 ? [sorted[after < 0 ? sorted.length - 1 : 0], undefined] : [sorted[after - 1], sorted[after]];
  const at = a && sample(a.field, lon, lat);

  if (!at || !b) return at;

  const next = sample(b.field, lon, lat);
  const k = (t - Number(a.time)) / (Number(b.time) - Number(a.time));

  return next ? [at[0] + (next[0] - at[0]) * k, at[1] + (next[1] - at[1]) * k] : at;
};
