/**
 * The tiles of the vector layers (`VectorTiles`): the tiles around the view, their keys, the order they are asked
 * for in, and the defaults the layers share.
 */

import type { GeoMap } from '../../map.ts';
import { mercatorX, mercatorY } from '../../util/geo.ts';
import type { Camera } from '../../wasm/isard.js';
import type { Priority } from '../../workers/basemap.worker.ts';

/** A tile: its level and its column and row at that level */
export type TileTriple = [z: number, x: number, y: number];

/** Street level: the zoom the extrusions, the streets' wind and the trees start at by default */
export const STREET_ZOOM = 15;

/** Tiles of a layer that follows the view, by default (the extrusions', the labels') */
export const MAX_TILES = 36;

/** Tiles nearest to the center asked for first: the others wait (for the raster tiles, for instance) */
export const NEAR_TILES = 4;

/** Milliseconds between two updates of the tiles of a layer while the camera moves */
export const VECTOR_MOVE_REFRESH_MS = 250;

/** A tile's key, `z/x/y` */
export const tileKey = (z: number, x: number, y: number): string => `${z}/${x}/${y}`;

/** The tile of a key `z/x/y` (zeros for the numbers it lacks) */
export const parseTileKey = (key: string): TileTriple => {
  const [z = 0, x = 0, y = 0] = key.split('/').map(Number);

  return [z, x, y];
};

/** The tiles of the engine's flat list of z, x, y triples */
export const tileTriples = (list: Uint32Array): TileTriple[] =>
  Array.from(
    { length: Math.floor(list.length / 3) },
    (_, i): TileTriple => [list[i * 3] ?? 0, list[i * 3 + 1] ?? 0, list[i * 3 + 2] ?? 0],
  );

/** The priority of the `index`th tile asked for, the nearest first: `near` for the first `NEAR_TILES`, `far` after */
export const nearPriority = (index: number, near: Priority = 'auto', far: Priority = 'low'): Priority =>
  index < NEAR_TILES ? near : far;

/**
 * The tiles of level `z` in view, within a window around the center (a tilted view's bounds reach far), the
 * `maxTiles` nearest to the center first
 */
export const tilesAround = (map: GeoMap, camera: Camera, z: number, maxTiles: number): [x: number, y: number][] => {
  const n = 2 ** z;
  const [west, south, east, north] = map.getBounds();
  const tx = (lon: number) => Math.floor(mercatorX(lon) * n);
  const ty = (lat: number) => Math.floor(mercatorY(lat) * n);
  const [cx, cy] = [mercatorX(camera.center[0]) * n, mercatorY(camera.center[1]) * n];
  const reach = Math.ceil(Math.sqrt(maxTiles)) + 2;
  const [x0, x1] = [Math.max(0, tx(west), Math.floor(cx) - reach), Math.min(n - 1, tx(east), Math.floor(cx) + reach)];
  const [y0, y1] = [Math.max(0, ty(north), Math.floor(cy) - reach), Math.min(n - 1, ty(south), Math.floor(cy) + reach)];
  const wanted = Array.from({ length: Math.max(0, y1 - y0 + 1) }, (_, j) => y0 + j).flatMap((y) =>
    Array.from({ length: Math.max(0, x1 - x0 + 1) }, (_, i): [number, number] => [x0 + i, y]),
  );

  wanted.sort((a, b) => Math.hypot(a[0] + 0.5 - cx, a[1] + 0.5 - cy) - Math.hypot(b[0] + 0.5 - cx, b[1] + 0.5 - cy));

  return wanted.slice(0, maxTiles);
};
