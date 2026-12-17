/**
 * Vector tiles in another tile grid (an OGC API tileset in Lambert-93, in a polar stereographic grid…) redrawn as the
 * Web Mercator tiles the workers draw. Each Mercator tile is made from the source tiles it spans, at the source level
 * of about its size: their features cut to their tile (no buffer twice), every point taken through the source CRS to
 * longitudes and latitudes and into the Mercator tile, then cut to it. A source is named for the workers by a URL
 * `regrid:<source>/{z}/{x}/{y}` that carries its URL template and its grid; its CRS must be built in, as the workers
 * do not see those an application registers.
 */

import type { TileFeature, TileLayer } from '../data/mvt.ts';
import { type ApplicationCrs, type Crs, forwardMany, getCrs, inverseMany } from '../geodesy/geodesy.api.ts';
import { latitude, longitude, mercatorX, mercatorY, tileUrl } from '../util/geo.ts';
import { clipLine, clipRing } from './clip.ts';
import type { TileGrid, TileGridMatrix } from './grid.ts';

/**
 * A source's grid as the workers read it: its CRS, its matrices completed, the coarsest first. The raster's planning
 * moved to Rust (`isard_layers::xyz::reprojection`), which the workers do not load: this copy goes with the vector
 * tiles of another grid's move to the vector tiles' task (slice 13.5)
 */
interface Resolved {
  crs: Crs | ApplicationCrs;
  matrices: (Required<Omit<TileGridMatrix, 'limits'>> & { limits: TileGridMatrix['limits'] | undefined })[];
  bounds: TileGrid['bounds'];
}

const resolveGrid = (grid: TileGrid): Resolved => {
  const matrices = (grid.matrices ?? [])
    .map((m, i) => ({
      id: m.id ?? i,
      resolution: m.resolution,
      resolutionY: m.resolutionY ?? m.resolution,
      origin: m.origin,
      tileWidth: m.tileWidth ?? 256,
      tileHeight: m.tileHeight ?? 256,
      matrixWidth: m.matrixWidth ?? Infinity,
      matrixHeight: m.matrixHeight ?? Infinity,
      limits: m.limits,
    }))
    .sort((a, b) => b.resolution - a.resolution);

  return { crs: getCrs(grid.crs), matrices, bounds: grid.bounds };
};

/** A box of the CRS around points of it (x, y, x, y…), NaN left out; undefined without any */
const box = (points: ArrayLike<number>): [number, number, number, number] | undefined => {
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];

  for (let k = 0; k + 1 < points.length; k += 2) {
    const [x, y] = [points[k] as number, points[k + 1] as number];

    if (!Number.isFinite(x) || !Number.isFinite(y)) continue;
    x0 = Math.min(x0, x);
    y0 = Math.min(y0, y);
    x1 = Math.max(x1, x);
    y1 = Math.max(y1, y);
  }

  return x0 <= x1 ? [x0, y0, x1, y1] : undefined;
};

/** A source in another grid: its tiles' URL template ({z} the matrix's id, {x} the column, {y} the row from the
 * north), its grid */
interface Source {
  tiles: string;
  grid: TileGrid;
}

/** The units across a tile made (MVT's usual extent) */
const EXTENT = 4096;
/** Tile units kept past each edge of a tile made: lines and outlines go on drawing their width up to the edge */
const BUFFER = 128;
/** Source tiles one tile is made from at most: coarser levels beyond */
const MAX_SOURCE_TILES = 16;
/** Points along each side of a tile projected into the source CRS for the box it spans */
const SAMPLES = 9;
/** Heap of a feature made, and of a point, about (bytes) */
const FEATURE_BYTES = 120;
const POINT_BYTES = 8;

/** The URL template the workers read a source in another grid by (`{z}`, `{x}`, `{y}` those of Web Mercator) */
export const regridTiles = (tiles: string, grid: TileGrid): string =>
  `regrid:${encodeURIComponent(JSON.stringify({ tiles, grid } satisfies Source))}/{z}/{x}/{y}`;

/** Sources parsed and their grids resolved, by the part of their URL before the tile */
const sources = new Map<string, { tiles: string; grid: Resolved }>();

/** A Web Mercator tile of a source in another grid, by its URL (`regridTiles`); undefined for another URL */
const parse = (url: string) => {
  const match = /^regrid:([^/]+)\/(\d+)\/(\d+)\/(\d+)$/.exec(url);

  if (!match) return undefined;

  const [, key = '', z, x, y] = match;
  const found = sources.get(key);

  if (found) return { source: found, z: Number(z), x: Number(x), y: Number(y) };

  const { tiles, grid }: Source = JSON.parse(decodeURIComponent(key));
  const source = { tiles, grid: resolveGrid(grid) };

  sources.set(key, source);

  return { source, z: Number(z), x: Number(x), y: Number(y) };
};

/** A box of the CRS (minimum x, minimum y, maximum x, maximum y) around Mercator tile `z`/`x`/`y` and its buffer, from
 * points along its edges and inside; undefined where the CRS has nothing there */
const spanned = (g: Resolved, z: number, x: number, y: number): [number, number, number, number] | undefined => {
  const n = 2 ** z;
  const margin = BUFFER / EXTENT;
  const steps = Array.from({ length: SAMPLES }, (_, i) => -margin + ((1 + 2 * margin) * i) / (SAMPLES - 1));
  // In one call for a built-in CRS (`forwardMany`)
  const points = new Float64Array(
    steps.flatMap((u) => steps.flatMap((v) => [longitude((x + u) / n), latitude((y + v) / n)])),
  );

  forwardMany(g.crs, points);

  return box(points);
};

/** The source tiles a box of the CRS spans in a matrix, within its size and limits */
const tilesIn = (m: Resolved['matrices'][number], [x0, y0, x1, y1]: [number, number, number, number]) => {
  const [w, h] = [m.resolution * m.tileWidth, m.resolutionY * m.tileHeight];
  const [l0, r0, l1, r1] = m.limits ?? [0, 0, m.matrixWidth - 1, m.matrixHeight - 1];
  const cols = [Math.max(l0, Math.floor((x0 - m.origin[0]) / w)), Math.min(l1, Math.floor((x1 - m.origin[0]) / w))];
  const rows = [Math.max(r0, Math.floor((m.origin[1] - y1) / h)), Math.min(r1, Math.floor((m.origin[1] - y0) / h))];
  const [c0 = 0, c1 = -1] = cols;
  const [s0 = 0, s1 = -1] = rows;

  return { cols: [c0, c1], rows: [s0, s1], count: Math.max(0, c1 - c0 + 1) * Math.max(0, s1 - s0 + 1), w, h };
};

/** The matrix a Mercator tile is made from: the one whose tiles are about its size, coarser while it would take more
 * than `MAX_SOURCE_TILES`; undefined where none has tiles there */
const matrixFor = (g: Resolved, box: [number, number, number, number]) => {
  const across = Math.max(box[2] - box[0], box[3] - box[1]);
  const nearest = g.matrices.reduce(
    (best, m, i) => {
      const off = Math.abs(Math.log2((m.resolution * m.tileWidth) / across));

      return off < best.off ? { i, off } : best;
    },
    { i: 0, off: Infinity },
  ).i;

  for (let i = nearest; i >= 0; i -= 1) {
    const m = g.matrices[i];

    if (!m) continue;

    const span = tilesIn(m, box);

    if (span.count <= MAX_SOURCE_TILES) return span.count > 0 ? { m, span } : undefined;
  }

  return undefined;
};

/** A point list in tile units of `extent`, as plain numbers interleaved */
type Points = number[];

/** A feature's point lists cut to its source tile (`extent` across), by its type */
const cutToSource = (f: TileFeature, extent: number): Points[] => {
  if (f.type === 1) {
    return f.geometry
      .map((ring) => Array.from(ring).filter((_, k, all) => inside(all, k - (k % 2), extent)))
      .filter((p) => p.length > 0);
  }
  if (f.type === 2) return f.geometry.flatMap((line) => clipLine(line, extent));

  return f.geometry.map((ring) => clipRing(ring, extent)).filter((ring) => ring.length >= 6);
};

/** Whether point `k` (its x index) of a list lies in a tile's square [0, `extent`) */
const inside = (points: ArrayLike<number>, k: number, extent: number): boolean => {
  const [px = -1, py = -1] = [points[k], points[k + 1]];

  return px >= 0 && px < extent && py >= 0 && py < extent;
};

/** A point list cut to the square of a tile made with its buffer, shifted back to its units */
const cutToTile = (type: 1 | 2 | 3, points: Points): Points[] => {
  const shifted = points.map((v) => v + BUFFER);
  const side = EXTENT + 2 * BUFFER;
  const cut = (): Points[] => {
    if (type === 1) return [shifted.filter((_, k, all) => inside(all, k - (k % 2), side))];

    return type === 2 ? clipLine(shifted, side) : [clipRing(shifted, side)];
  };

  return cut()
    .filter((p) => p.length >= (type === 3 ? 6 : 2))
    .map((p) => p.map((v) => v - BUFFER));
};

/**
 * Mercator tile `z`/`x`/`y` of a source in another grid, by its URL (`regridTiles`), its source tiles read by `fetch`
 * (decoded, shared): its layers, undefined where the source has nothing there; `false` for another URL
 */
export const regriddedTile = (
  url: string,
  fetch: (url: string) => Promise<Map<string, TileLayer> | undefined>,
): Promise<Map<string, TileLayer> | undefined> | false => {
  const parsed = parse(url);

  if (!parsed) return false;

  const { source, z, x, y } = parsed;
  const g = source.grid;
  const n = 2 ** z;

  if (g.bounds) {
    const [w, s, e, north] = g.bounds;

    if (longitude((x + 1) / n) <= w || longitude(x / n) >= e) return Promise.resolve(undefined);
    if (latitude(y / n) <= s || latitude((y + 1) / n) >= north) return Promise.resolve(undefined);
  }

  const box = spanned(g, z, x, y);
  const chosen = box && matrixFor(g, box);

  if (!chosen) return Promise.resolve(undefined);

  const { m, span } = chosen;
  const [c0 = 0, c1 = -1] = span.cols;
  const [r0 = 0, r1 = -1] = span.rows;
  const wanted = Array.from({ length: c1 - c0 + 1 }, (_, i) => c0 + i).flatMap((col) =>
    Array.from({ length: r1 - r0 + 1 }, (_, j) => [col, r0 + j] as const),
  );

  return Promise.all(wanted.map(([col, row]) => fetch(tileUrl(source.tiles, m.id, col, row)))).then((tiles) => {
    const out = new Map<string, { features: TileFeature[]; points: number }>();

    tiles.forEach((tile, t) => {
      const [col, row] = wanted[t] ?? [0, 0];

      tile?.forEach((layer, name) => {
        const into = out.get(name) ?? { features: [], points: 0 };
        const cut = layer.features.map((f) => cutToSource(f, layer.extent));
        // The layer's points in the source CRS, to longitudes and latitudes in one call, then the Mercator tile's units
        const xy = new Float64Array(cut.reduce((sum, parts) => parts.reduce((s, p) => s + p.length, sum), 0));
        let k = 0;

        cut.forEach((parts) => {
          parts.forEach((points) => {
            for (let i = 0; i + 1 < points.length; i += 2) {
              xy[k] = m.origin[0] + (col + (points[i] ?? 0) / layer.extent) * span.w;
              xy[k + 1] = m.origin[1] - (row + (points[i + 1] ?? 0) / layer.extent) * span.h;
              k += 2;
            }
          });
        });
        inverseMany(g.crs, xy);
        k = 0;

        const project = (points: number[]): number[] => {
          const placed = points.map((_, i) =>
            i % 2 === 0
              ? (mercatorX(xy[k + i] ?? Number.NaN) * n - x) * EXTENT
              : (mercatorY(xy[k + i] ?? Number.NaN) * n - y) * EXTENT,
          );

          k += points.length;

          return placed;
        };

        layer.features.forEach((f, index) => {
          const { type } = f;

          // A feature whose geometry type is not said: nothing to cut it as
          if (type === 0) return;

          const geometry = (cut[index] ?? [])
            .map(project)
            .filter((points) => points.every(Number.isFinite))
            .flatMap((points) => cutToTile(type, points))
            .map((points) => Int32Array.from(points, Math.round));

          if (geometry.length === 0) return;
          into.features.push({ type, properties: { ...f.properties }, geometry });
          into.points += geometry.reduce((sum, p) => sum + p.length / 2, 0);
        });
        out.set(name, into);
      });
    });

    const layers = new Map<string, TileLayer>(
      [...out]
        .filter(([, { features }]) => features.length > 0)
        .map(([name, { features, points }]) => [
          name,
          { extent: EXTENT, features, bytes: features.length * FEATURE_BYTES + points * POINT_BYTES },
        ]),
    );

    return layers.size > 0 ? layers : undefined;
  });
};
