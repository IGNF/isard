/**
 * The grid module (`isard_grid_bg.wasm`) as the workers (and the page without them) run it: a GRIB2 or NetCDF file's
 * bytes to its grids' descriptions and values. Nothing of the page: the basemap workers import it.
 */

import { request } from '../util/fetch.ts';
import initGrid, { readGrids, streetFlow } from '../wasm/isard_grid.js';

/** A grid's description as the grid module gives it (JSON): a grid without its values */
export interface GridDescription {
  name: string;
  standardName: string | null;
  units: string | null;
  level: { kind: string; value: number | null } | null;
  time: number | null;
  width: number;
  height: number;
  bounds: (number | null)[];
}

/** The grid module, loaded once (from `module`), again after a failure */
const grid: { ready?: Promise<unknown> | undefined } = {};

/** The grid module loaded from `module`, once (again after a failure) */
const gridModule = async (module: string | URL): Promise<void> => {
  const ready = grid.ready ?? initGrid({ module_or_path: request(module) });

  grid.ready = ready;
  await ready.catch((error: unknown) => {
    grid.ready = undefined;
    throw error;
  });
};

/** The flows of a city's streets for a wind of 1 m/s towards the east and one towards the north, their east and north
 * velocities in each of `width` × `height` cells */
export interface StreetFlows {
  eastU: Float32Array;
  eastV: Float32Array;
  northU: Float32Array;
  northV: Float32Array;
}

/**
 * The streets' flows round buildings (their rings in cells from the north-west corner: `points` interleaved, the
 * first point of each ring, the first ring of each polygon, each with its end), by the grid module (`module`), after
 * `iterations` sweeps
 */
export const streetFlows = async (
  buildings: { points: Float64Array; ringStart: Uint32Array; polygonStart: Uint32Array },
  width: number,
  height: number,
  iterations: number,
  module: string | URL,
): Promise<StreetFlows> => {
  await gridModule(module);

  const flow = streetFlow(buildings.points, buildings.ringStart, buildings.polygonStart, width, height, iterations);

  try {
    return { eastU: flow.eastU(), eastV: flow.eastV(), northU: flow.northU(), northV: flow.northV() };
  } finally {
    flow.free();
  }
};

/** Whether a value is a grid's description as the grid module writes it */
const isDescription = (value: unknown): value is GridDescription =>
  typeof value === 'object' &&
  value !== null &&
  'name' in value &&
  'width' in value &&
  'height' in value &&
  'bounds' in value &&
  Array.isArray(value.bounds);

/**
 * The grids of a GRIB2 or classic NetCDF file's bytes, read by the grid module (`module`: its URL, loaded on first
 * use): their descriptions and values, apart (the values to transfer from a worker)
 */
export const decodeGrids = async (
  bytes: Uint8Array,
  module: string | URL,
): Promise<{ grids: GridDescription[]; values: Float32Array[] }> => {
  await gridModule(module);

  const set = readGrids(bytes);

  try {
    const grids: GridDescription[] = [];
    const values: Float32Array[] = [];

    for (let i = 0; i < set.count(); i++) {
      const description: unknown = JSON.parse(set.meta(i));

      if (!isDescription(description)) throw new Error('isard: a grid without its description');
      grids.push(description);
      values.push(set.values(i));
    }

    return { grids, values };
  } finally {
    set.free();
  }
};
