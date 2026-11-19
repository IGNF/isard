/**
 * The tiles of the vector layers (`VectorTiles`): the tiles around the view, their keys, the order they are asked
 * for in, and the defaults the layers share.
 */

import type { Priority } from '../../decoding/basemap/protocol.ts';
import type { GeoMap } from '../../map.ts';
import { mercatorX, mercatorY } from '../../util/geo.ts';
import type { Camera } from '../../wasm/isard_webgpu.js';

/** A tile: its level and its column and row at that level */
export type TileTriple = [z: number, x: number, y: number];

/** Street level: the zoom the extrusions, the streets' wind and the trees start at by default */
export const STREET_ZOOM = 15;

/** Tiles of a layer that follows the view, by default (the extrusions', the labels') */
export const MAX_TILES = 36;

/** Tiles nearest to the center asked for first: the others wait (for the raster tiles, for instance) */
const NEAR_TILES = 4;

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

/** A tile's column at level `z` brought back into the world (the columns past the antimeridian are those of its other
 * side) */
export const wrapColumn = (x: number, z: number): number => {
  const n = 2 ** z;

  return ((x % n) + n) % n;
};

/**
 * The tiles of level `z` in view, within a window around the center (a tilted view's bounds reach far), the
 * `maxTiles` nearest to the center first. Across the antimeridian, the window's columns go on round the world (the
 * view's bounds, which stop at ±180°, no longer limit them)
 */
export const tilesAround = (map: GeoMap, camera: Camera, z: number, maxTiles: number): [x: number, y: number][] => {
  const n = 2 ** z;
  const [west, south, east, north] = map.getBounds();
  const tx = (lon: number) => Math.floor(mercatorX(lon) * n);
  const ty = (lat: number) => Math.floor(mercatorY(lat) * n);
  const [cx, cy] = [mercatorX(camera.center[0]) * n, mercatorY(camera.center[1]) * n];
  const reach = Math.ceil(Math.sqrt(maxTiles)) + 2;
  const [left, right] = [Math.floor(cx) - reach, Math.floor(cx) + reach];
  const across = left < 0 || right > n - 1;
  const [x0, x1] = across ? [left, right] : [Math.max(left, tx(west)), Math.min(right, tx(east))];
  const [y0, y1] = [Math.max(0, ty(north), Math.floor(cy) - reach), Math.min(n - 1, ty(south), Math.floor(cy) + reach)];
  const wanted = Array.from({ length: Math.max(0, y1 - y0 + 1) }, (_, j) => y0 + j).flatMap((y) =>
    Array.from({ length: Math.max(0, x1 - x0 + 1) }, (_, i): [number, number] => [x0 + i, y]),
  );

  wanted.sort((a, b) => Math.hypot(a[0] + 0.5 - cx, a[1] + 0.5 - cy) - Math.hypot(b[0] + 0.5 - cx, b[1] + 0.5 - cy));

  // Each tile once (at a low level, the window can go round the whole world)
  const seen = new Set<string>();

  return wanted
    .map(([x, y]): [number, number] => [wrapColumn(x, z), y])
    .filter(([x, y]) => {
      const k = `${x}/${y}`;

      if (seen.has(k)) return false;
      seen.add(k);

      return true;
    })
    .slice(0, maxTiles);
};

/** Whether tile `a` holds tile `b` or `b` holds `a` (one is the other's ancestor, or they are the same) */
export const nested = ([za, xa, ya]: TileTriple, [zb, xb, yb]: TileTriple): boolean => {
  const d = Math.abs(za - zb);

  return za <= zb ? xb >> d === xa && yb >> d === ya : xa >> d === xb && ya >> d === yb;
};

/**
 * Whether a tile drawn out of the view (`old`, of an earlier view: a level before a zoom) can go without leaving a
 * hole: the view's tiles over its ground (`view`: its ancestor, or its descendants) all drawn (`drawn`, by key), or
 * none of them over it (out of view)
 */
export const replaced = (old: TileTriple, view: readonly TileTriple[], drawn: ReadonlySet<string>): boolean =>
  view.filter((t) => nested(t, old)).every((t) => drawn.has(tileKey(...t)));
