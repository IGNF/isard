/** The wind of a city's streets: the buildings of the vector tiles around a square, laid on its grid of cells, and
 * the flow round them for a wind towards the east and one towards the north (the grid module) */

import { polygons } from '../../decoding/basemap/polygons.ts';
import type { Priority } from '../../decoding/basemap/protocol.ts';
import { aborted, type Renderer } from '../../decoding/basemap/tiles.ts';
import { request } from '../../util/fetch.ts';
import initGrid, { streetFlow } from '../../wasm/isard_grid.js';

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

/** What a street flow is asked with: its square (Mercator: west, north, east, south) and grid, the tiles of level `z`
 * over it (x, y pairs), the sweeps, the grid module's URL */
export interface StreetWork {
  module: string;
  z: number;
  tiles: number[];
  bounds: [x0: number, y0: number, x1: number, y1: number];
  width: number;
  height: number;
  iterations: number;
  priority?: Priority;
}

/** The streets' flows of a square: the buildings of its tiles in cells (those away from it left out), then solved */
export const streetFlowOf = async (r: Renderer, work: StreetWork & { id: number }): Promise<StreetFlows> => {
  const { z, tiles, bounds, width, height, iterations, module, priority, id } = work;
  const [x0, y0, x1, y1] = bounds;
  const points: number[] = [];
  const ringStart: number[] = [];
  const polygonStart: number[] = [];

  const n = 2 ** z;

  for (let t = 0; t + 1 < tiles.length; t += 2) {
    // A column past the antimeridian (the square across it): the tile of the world's other side, a turn away
    const column = tiles[t] ?? 0;
    const wrapped = ((column % n) + n) % n;
    const turn = (column - wrapped) / n;
    const tile = await polygons(r, { z, x: wrapped, y: tiles[t + 1] ?? 0, id, priority });

    // A square no longer wanted (the view went on): not solved, its worker free for the tiles
    if (aborted.has(id)) throw new Error('aborted');
    if (!tile) continue;

    const { points: merc, ringStart: rings, polygonStart: starts } = tile.arrays;

    for (let p = 0; p + 1 < starts.length; p++) {
      const [first, end] = [starts[p] ?? 0, starts[p + 1] ?? 0];
      const from = rings[first] ?? 0;
      const to = rings[end] ?? 0;
      // Its points' bounds in Mercator: away from the square, left out
      let [minX, minY, maxX, maxY] = [Infinity, Infinity, -Infinity, -Infinity];

      for (let k = from; k < to; k++) {
        const [mx, my] = [(merc[k * 2] ?? 0) + turn, merc[k * 2 + 1] ?? 0];

        minX = Math.min(minX, mx);
        minY = Math.min(minY, my);
        maxX = Math.max(maxX, mx);
        maxY = Math.max(maxY, my);
      }
      if (maxX < x0 || minX > x1 || maxY < y0 || minY > y1) continue;

      polygonStart.push(ringStart.length);
      for (let ring = first; ring < end; ring++) {
        ringStart.push(points.length / 2);
        for (let k = rings[ring] ?? 0; k < (rings[ring + 1] ?? 0); k++) {
          points.push(
            (((merc[k * 2] ?? 0) + turn - x0) / (x1 - x0)) * width,
            (((merc[k * 2 + 1] ?? 0) - y0) / (y1 - y0)) * height,
          );
        }
      }
    }
  }
  ringStart.push(points.length / 2);
  polygonStart.push(ringStart.length - 1);

  return streetFlows(
    {
      points: Float64Array.from(points),
      ringStart: Uint32Array.from(ringStart),
      polygonStart: Uint32Array.from(polygonStart),
    },
    width,
    height,
    iterations,
    module,
  );
};
