/**
 * A relief of several sources: each source's altitudes of a tile composed over those before it, within its bounds
 * and its mask, in the loader the engine draws its relief from. Every layer standing on the relief, and
 * `elevationAt`, follow the composed surface.
 */

import type { Position } from '../layers/features.ts';
import type { TerrainMode, TerrainSource } from '../types.ts';
import { httpError, request } from '../util/fetch.ts';
import { mercatorX, mercatorY, tileUrl } from '../util/geo.ts';

/** The altitudes of a tile: 256 × 256, rows from the north, null where there is no tile */
type Loader = (z: number, x: number, y: number, signal: AbortSignal) => Promise<Float32Array | null>;

/** A polygon a source keeps to */
type Mask = NonNullable<TerrainSource['mask']>;

/** A source of the composition: its altitudes (`load`) or a constant (`height`), where it applies and how */
export interface ComposedSource {
  load?: Loader;
  height?: number;
  /** Its finest level: finer tiles are cut from its tile of this level */
  maxZoom: number;
  bounds?: TerrainSource['bounds'];
  mask?: Mask;
  mode: TerrainMode;
}

const SIZE = 256;
const PIXELS = SIZE * SIZE;

/** The tiles of the levels sources stop at, kept for the finer tiles cut from them */
const KEPT = 64;

/**
 * The raw altitudes of a tile URL ({z}, {x}, {y} or {bbox} in the Mercator metres of a body of `radius`): 256 × 256
 * little-endian floats, maybe followed by the validity mask of an ArcGIS image service (its invalid pixels NaN)
 */
export const float32Loader =
  (url: string, radius: number): Loader =>
  async (z, x, y, signal) => {
    const half = Math.PI * radius;
    const size = (2 * half) / 2 ** z;
    const bbox = [-half + x * size, half - (y + 1) * size, -half + (x + 1) * size, half - y * size].join(',');
    const tile = tileUrl(url, z, x, y).replace('{bbox}', bbox);
    const response = await request(tile, { signal });

    if (response.status === 404 || response.status === 204 || response.status === 410) return null;
    if (!response.ok) throw httpError(tile, response.status);

    const buffer = await response.arrayBuffer();

    // A server error may come as a 200 with an XML exception: only a grid counts
    if (buffer.byteLength !== PIXELS * 4 && buffer.byteLength !== PIXELS * 4 + PIXELS / 8) {
      throw new Error(`isard: ${tile}: not a grid of 256 × 256 floats`);
    }

    const view = new DataView(buffer);
    const heights = Float32Array.from({ length: PIXELS }, (_, i) => view.getFloat32(i * 4, true));
    const mask = new Uint8Array(buffer, PIXELS * 4);

    if (mask.length > 0) {
      for (let i = 0; i < PIXELS; i += 1) {
        if (((mask[i >> 3] as number) & (0x80 >> (i & 7))) === 0) heights[i] = Number.NaN;
      }
    }

    return heights;
  };

/** A promise made once per key and kept, the oldest forgotten past `KEPT`, a failed one at once */
const keeper = <T>() => {
  const kept = new Map<string, Promise<T>>();

  return (key: string, make: () => Promise<T>): Promise<T> => {
    const found = kept.get(key);

    if (found) return found;

    const promise = make();

    kept.set(key, promise);
    if (kept.size > KEPT) kept.delete(kept.keys().next().value as string);
    promise.catch(() => kept.delete(key));

    return promise;
  };
};

/**
 * A loader cut down to its finest level: a finer tile is the part of its ancestor at `maxZoom`, interpolated between
 * its pixels (the nearest where one around is missing). The ancestor is fetched once for all its descendants
 */
const levelled = (load: Loader, maxZoom: number): Loader => {
  const keep = keeper<Float32Array | null>();

  return async (z, x, y, signal) => {
    if (z <= maxZoom) return load(z, x, y, signal);

    const d = z - maxZoom;
    const [ax, ay] = [x >> d, y >> d];
    // Not aborted with the first tile asking: the others need it too
    const parent = await keep(`${ax}/${ay}`, () => load(maxZoom, ax, ay, new AbortController().signal));

    signal.throwIfAborted();
    if (!parent) return null;

    const scale = 2 ** -d;
    const [ox, oy] = [(x - (ax << d)) * SIZE * scale, (y - (ay << d)) * SIZE * scale];
    const out = new Float32Array(PIXELS);
    const at = (i: number, j: number) => parent[Math.min(j, SIZE - 1) * SIZE + Math.min(i, SIZE - 1)] as number;

    for (let row = 0; row < SIZE; row += 1) {
      const v = Math.max(0, oy + (row + 0.5) * scale - 0.5);
      const j = Math.floor(v);
      const fy = v - j;

      for (let col = 0; col < SIZE; col += 1) {
        const u = Math.max(0, ox + (col + 0.5) * scale - 0.5);
        const i = Math.floor(u);
        const fx = u - i;
        const [a, b, c, e] = [at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1)];
        const top = a + (b - a) * fx;
        const blended = top + (c + (e - c) * fx - top) * fy;

        out[row * SIZE + col] = Number.isNaN(blended) ? at(Math.round(u), Math.round(v)) : blended;
      }
    }

    return out;
  };
};

/** The rings of a mask in the pixels of tile `z`/`x`/`y` */
const ringsIn = (mask: Mask, z: number, x: number, y: number): [number, number][][] => {
  const polygons = mask.type === 'Polygon' ? [mask.coordinates] : mask.coordinates;
  const n = 2 ** z;
  const pixel = ([lon = 0, lat = 0]: Position): [number, number] => [
    (mercatorX(lon) * n - x) * SIZE,
    (mercatorY(lat) * n - y) * SIZE,
  ];

  return polygons.flatMap((rings) => rings.map((ring) => ring.map(pixel)));
};

/**
 * The pixels of tile `z`/`x`/`y` a source applies to: true for all of them, false for none, else 1 for those
 * within its bounds and its mask (the pixels' centers; the mask's rings even-odd, as a GeoJSON polygon's holes)
 */
export const coverage = (
  { bounds, mask }: Pick<ComposedSource, 'bounds' | 'mask'>,
  z: number,
  x: number,
  y: number,
): boolean | Uint8Array => {
  const n = 2 ** z;
  // The box of each in the tile's pixels: west, north, east, south
  const box = (w: number, s: number, e: number, nn: number) => [
    (mercatorX(w) * n - x) * SIZE,
    (mercatorY(nn) * n - y) * SIZE,
    (mercatorX(e) * n - x) * SIZE,
    (mercatorY(s) * n - y) * SIZE,
  ];
  const rings = mask ? ringsIn(mask, z, x, y) : [];
  const points = rings.flat();
  const boxes = [
    ...(bounds ? [box(...bounds)] : []),
    ...(mask
      ? [
          [
            Math.min(...points.map(([px]) => px)),
            Math.min(...points.map(([, py]) => py)),
            Math.max(...points.map(([px]) => px)),
            Math.max(...points.map(([, py]) => py)),
          ],
        ]
      : []),
  ];

  if (boxes.some(([w = 0, nn = 0, e = 0, s = 0]) => e <= 0 || w >= SIZE || s <= 0 || nn >= SIZE)) return false;
  if (!mask && boxes.every(([w = 0, nn = 0, e = 0, s = 0]) => w <= 0 && nn <= 0 && e >= SIZE && s >= SIZE)) return true;

  const out = new Uint8Array(PIXELS);
  const [bw = 0, bn = 0, be = SIZE, bs = SIZE] = bounds ? (boxes[0] ?? []) : [];

  for (let row = 0; row < SIZE; row += 1) {
    const cy = row + 0.5;

    if (cy < bn || cy > bs) continue;

    // Where the rings cross the row, west to east: inside between each pair
    const crossings = mask
      ? rings
          .flatMap((ring) =>
            ring.slice(1).flatMap(([x1, y1], k) => {
              const [x0, y0] = ring[k] as [number, number];

              return y0 <= cy !== y1 <= cy ? [x0 + ((cy - y0) / (y1 - y0)) * (x1 - x0)] : [];
            }),
          )
          .sort((a, b) => a - b)
      : [Number.NEGATIVE_INFINITY, Number.POSITIVE_INFINITY];

    for (let k = 0; k + 1 < crossings.length; k += 2) {
      const from = Math.max(Math.ceil((crossings[k] as number) - 0.5), Math.ceil(bw - 0.5), 0);
      const to = Math.min(Math.floor((crossings[k + 1] as number) - 0.5), Math.floor(be - 0.5), SIZE - 1);

      out.fill(1, row * SIZE + from, row * SIZE + to + 1);
    }
  }

  return out;
};

/**
 * A loader of the relief composed of `sources`, in order: each one's altitudes laid over those before it where it has
 * some (above `below`, the body's no-data), within its bounds and mask; `add` and `subtract` raise or lower them
 * there. NaN where no source has an altitude (the engine fills them), null where no source has a tile
 */
export const composedTerrainLoader = (sources: ComposedSource[], below: number): Loader => {
  const levelledSources = sources.map((source) => ({
    ...source,
    load: source.load && levelled(source.load, source.maxZoom),
  }));

  /** Whether a source's altitudes of a tile replace all those under it: every pixel covered and with an altitude */
  const whole = (
    source: Pick<ComposedSource, 'mode' | 'height'>,
    cover: boolean | Uint8Array,
    grid: Float32Array | null,
  ) =>
    source.mode === 'replace' &&
    cover === true &&
    (grid ? grid.every((h) => h > below) : source.height !== undefined && source.height > below);

  return async (z, x, y, signal) => {
    const covers = levelledSources.map((source) => coverage(source, z, x, y));
    const grids: (Float32Array | null)[] = levelledSources.map(() => null);
    // From the top down, until a source replaces every altitude under it: those below it are not fetched (inland, the
    // IGN's relief alone over the worldwide one; at a border or the coast, both)
    let first = 0;

    for (let k = levelledSources.length - 1; k >= 0; k -= 1) {
      const [source, cover] = [levelledSources[k], covers[k]];

      if (!source || cover === undefined || cover === false) continue;
      grids[k] = (await source.load?.(z, x, y, signal)) ?? null;
      if (whole(source, cover, grids[k] ?? null)) {
        first = k;
        break;
      }
    }

    const found = levelledSources.some(
      (source, k) => k >= first && covers[k] !== false && (grids[k] || source.height !== undefined),
    );

    if (!found) return null;

    const out = new Float32Array(PIXELS).fill(Number.NaN);

    levelledSources.forEach((source, k) => {
      if (k < first) return;

      const cover = covers[k];
      const grid = grids[k];

      if (cover === undefined || cover === false || (!grid && source.height === undefined)) return;

      const sign = source.mode === 'subtract' ? -1 : 1;

      for (let i = 0; i < PIXELS; i += 1) {
        const value = grid ? (grid[i] as number) : (source.height as number);

        // NaN fails the test too: no altitude there
        if ((cover !== true && cover[i] === 0) || !(value > below)) continue;

        out[i] = source.mode === 'replace' ? value : (out[i] as number) + sign * value;
      }
    });

    return out;
  };
};
