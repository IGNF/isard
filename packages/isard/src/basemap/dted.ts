/** DTED cells as the engine's relief: a cell read whole on first use, each Web Mercator tile sampled from it */

import { type DtedCell, dtedHeight, parseDted } from '../data/dted.ts';
import type { TerrainLoader } from '../settings.ts';
import { latitude, longitude } from '../util/geo.ts';

/** A URL of a DTED cell: `.dt0`, `.dt1`, `.dt2` */
export const isDted = (url: string): boolean => /\.dt[0-2](?:[?#]|$)/i.test(url);

/** The finest level worth drawing a cell's level at (its posts some 1 km, 90 m and 30 m apart): finer, its tiles of
 * that level are interpolated */
export const dtedMaxZoom = (url: string): number =>
  ({ '0': 8, '1': 11, '2': 13 })[/\.dt([0-2])/i.exec(url)?.[1] ?? '2'] ?? 13;

/** Values a tile side */
const SIZE = 256;

/** A tile's 256 × 256 heights sampled at their pixels' centers, NaN off the cell; null where the cell is not */
export const dtedTile = (cell: DtedCell, z: number, x: number, y: number): Float32Array | null => {
  const n = 2 ** z;
  const [west, east] = [longitude(x / n), longitude((x + 1) / n)];
  const [north, south] = [latitude(y / n), latitude((y + 1) / n)];
  const [cellEast, cellNorth] = [
    cell.west + (cell.columns - 1) * cell.lonInterval,
    cell.south + (cell.rows - 1) * cell.latInterval,
  ];

  if (east <= cell.west || west >= cellEast || north <= cell.south || south >= cellNorth) return null;

  const out = new Float32Array(SIZE * SIZE);
  const lons = Array.from({ length: SIZE }, (_, col) => longitude((x + (col + 0.5) / SIZE) / n));

  for (let row = 0; row < SIZE; row += 1) {
    const lat = latitude((y + (row + 0.5) / SIZE) / n);

    lons.forEach((lon, col) => {
      out[row * SIZE + col] = dtedHeight(cell, lon, lat);
    });
  }

  return out;
};

/** The relief of the DTED cell at `url`, fetched on first use (again if that fails) */
export const dtedTerrainLoader = (url: string): TerrainLoader => {
  const cell: { promise?: Promise<DtedCell> } = {};
  const read = () => {
    cell.promise ??= fetch(url)
      .then((response) => {
        if (!response.ok) throw new Error(`isard: DTED ${url}: ${response.status}`);

        return response.arrayBuffer();
      })
      .then(parseDted);
    cell.promise.catch(() => {
      delete cell.promise;
    });

    return cell.promise;
  };

  return async (z, x, y, signal) => {
    const got = await read();

    signal.throwIfAborted();

    return dtedTile(got, z, x, y);
  };
};
