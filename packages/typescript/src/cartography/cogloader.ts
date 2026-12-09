/**
 * Cloud-Optimized GeoTIFF, the planning half: its head read once (`readCog`), its levels the matrices of a tile grid
 * in its CRS, each tile a range of its file, reprojected into the Web Mercator tiles the engine draws as the other
 * grids are (`grid.ts`); the loaders of a raster layer (colors) and of the relief (values).
 */

import { type CrsLike, getCrs } from '../geodesy/geodesy.api.ts';
import { type Ramp, rampTexels } from '../util/color.ts';
import { tileSamples, valuesOf, valuesResampler } from './cog.ts';
import { planTile, type RemoteReprojection, type Resolved, resolveGrid, type TileGridMatrix } from './grid.ts';
import { type Job, resampler } from './resample.ts';
import { type Cog, type CogDecoding, readCog } from './tiff.ts';

/** A URL of a GeoTIFF (`.tif`, `.tiff`): read as a COG */
export const isCog = (url: string): boolean => /\.tiff?(?:[?#]|$)/i.test(url);

/** The values of a planned tile of a COG drawn in a worker; undefined when the map has no workers (in the page) */
export type RemoteValues = (
  job: Job,
  tile: [z: number, x: number, y: number],
  signal: AbortSignal,
) => Promise<Float32Array | null> | undefined;

/** The longitudes and latitudes around a box of the CRS (its edges projected), west, south, east, north */
const lonLatBounds = (cog: Cog, grid: Resolved): [number, number, number, number] => {
  const [full] = cog.levels;
  const [ox, oy] = cog.origin;
  const [sx, sy] = cog.resolution;
  const [x1, y1] = [ox + (full?.width ?? 0) * sx, oy - (full?.height ?? 0) * sy];
  const steps = Array.from({ length: 17 }, (_, i) => i / 16);
  const edges = steps.flatMap((t) => [
    [ox + (x1 - ox) * t, oy],
    [ox + (x1 - ox) * t, y1],
    [ox, oy + (y1 - oy) * t],
    [x1, oy + (y1 - oy) * t],
  ]);
  const points = edges
    .map(([x = 0, y = 0]) => grid.crs.inverse([x, y]))
    .filter(([lon, lat]) => Number.isFinite(lon) && Number.isFinite(lat));
  const lons = points.map(([lon = 0]) => lon);
  const lats = points.map(([, lat = 0]) => lat);

  return [Math.min(...lons), Math.min(...lats), Math.max(...lons), Math.max(...lats)];
};

/** A COG's levels as a tile grid in its CRS (its own, or `crs`), each tile a range of its file */
export const cogGrid = (cog: Cog, crs?: CrsLike): Resolved => {
  const named = crs ?? (cog.epsg === undefined ? undefined : `EPSG:${cog.epsg}`);

  if (named === undefined) throw new Error(`isard: the CRS of ${cog.url} is one of its own: give it (crs)`);

  const [full] = cog.levels;
  const [sx, sy] = cog.resolution;
  const matrices = cog.levels.map((level, id): TileGridMatrix => {
    // An overview's pixels: the full image's, as many times larger as it is smaller
    const scale = (full?.width ?? level.width) / level.width;

    return {
      id,
      resolution: sx * scale,
      resolutionY: sy * ((full?.height ?? level.height) / level.height),
      origin: cog.origin,
      tileWidth: level.tileWidth,
      tileHeight: level.tileHeight,
      matrixWidth: Math.ceil(level.width / level.tileWidth),
      matrixHeight: Math.ceil(level.height / level.tileHeight),
    };
  });
  const grid = resolveGrid({ crs: getCrs(named), matrices });
  const bounds = lonLatBounds(cog, grid);

  return {
    ...resolveGrid({ crs: grid.crs, matrices, bounds }),
    tile: (id, col, row) => {
      const level = cog.levels[Number(id)];
      const across = Math.ceil((level?.width ?? 0) / (level?.tileWidth ?? 1));

      if (!level || col < 0 || row < 0 || col >= across || row * level.tileHeight >= level.height) return undefined;

      const index = row * across + col;
      const length = level.counts[index] ?? 0;

      // A tile left out: nothing there
      if (length === 0) return undefined;

      return {
        url: cog.url,
        range: [level.offsets[index] ?? 0, length],
        valid: [
          Math.min(level.tileWidth, level.width - col * level.tileWidth),
          Math.min(level.tileHeight, level.height - row * level.tileHeight),
        ],
      };
    },
  };
};

/** The values of a COG's coarsest level: their least and greatest, none if it has no values */
const valueRange = async (cog: Cog): Promise<[number, number] | undefined> => {
  const coarse = cog.levels.at(-1);

  if (!coarse) return undefined;

  const { tileWidth: w, tileHeight: h } = coarse;
  const across = Math.ceil(coarse.width / w);
  const ranges = await Promise.all(
    coarse.offsets.map(async (offset, i): Promise<[number, number]> => {
      const placed = { url: cog.url, x: 0, y: 0, w, h, range: [offset, coarse.counts[i] ?? 0] as [number, number] };
      const samples = await tileSamples(placed, cog.decoding);
      const values = samples ? valuesOf(samples, w * h, cog.decoding) : new Float32Array();
      // Its pixels within the image only: a tile at the right or bottom edge goes beyond
      const [vw, vh] = [
        Math.min(w, coarse.width - (i % across) * w),
        Math.min(h, coarse.height - Math.floor(i / across) * h),
      ];
      let [min, max] = [Infinity, -Infinity];

      for (let row = 0; row < vh && values.length > 0; row += 1) {
        for (let col = 0; col < vw; col += 1) {
          const v = values[row * w + col] as number;

          if (v < min) min = v;
          if (v > max) max = v;
        }
      }

      return [min, max];
    }),
  );
  const min = Math.min(...ranges.map(([lo]) => lo));
  const max = Math.max(...ranges.map(([, hi]) => hi));

  return min <= max ? [min, max] : undefined;
};

/**
 * The colors of a COG of one sample (and maybe its alpha): `ramp`, else grey between the least and greatest values of
 * its coarsest level; none for RGB, for bytes (grey as they are), and for JPEG and WebP (images)
 */
const colorsOf = async (cog: Cog, ramp: Ramp | undefined): Promise<CogDecoding['colors']> => {
  if (ramp) return rampTexels(ramp);

  const d = cog.decoding;
  const image = d.compression === 7 || d.compression === 50001;
  const colored = d.samples >= 3 && d.photometric !== 1;

  if (image || colored || (d.bits === 8 && d.format === 'uint')) return undefined;

  const range = await valueRange(cog);

  return (
    range &&
    rampTexels([
      [range[0], '#000000'],
      [range[1], '#ffffff'],
    ])
  );
};

/** A promise made on first use and kept, forgotten if it fails (asked again by the next use) */
const kept = <T>(make: () => Promise<T>): (() => Promise<T>) => {
  const made: { promise?: Promise<T> } = {};

  return () => {
    if (made.promise) return made.promise;

    const promise = make();

    made.promise = promise;
    promise.catch(() => {
      delete made.promise;
    });

    return promise;
  };
};

/** A COG's grid and decoding, read on first use; its URL against the page (the workers read its tiles) */
const opened = (url: string, crs: CrsLike | undefined, ramp: Ramp | undefined | false) =>
  kept(async () => {
    const base = typeof document === 'undefined' ? undefined : document.baseURI;
    const cog = await readCog(base ? new URL(url, base).href : url);
    const colors = ramp === false ? undefined : await colorsOf(cog, ramp);

    return { grid: cogGrid(cog, crs), decoding: { ...cog.decoding, ...(colors ? { colors } : {}) } };
  });

/**
 * A raster loader of the COG at `url`: Web Mercator tiles of `size` pixels, planned here, drawn in a worker of the map
 * through `remote` when it can, else in the page. One sample is colored by `ramp` (else grey)
 */
export const cogRasterLoader = (
  url: string,
  { ramp, crs }: { ramp?: Ramp | undefined; crs?: CrsLike | undefined },
  size: number,
  remote?: RemoteReprojection,
): ((z: number, x: number, y: number, signal: AbortSignal) => Promise<ImageBitmap | null>) => {
  const cog = opened(url, crs, ramp);
  const local: { draw?: ReturnType<typeof resampler>['draw'] } = {};

  return async (z, x, y, signal) => {
    const { grid, decoding } = await cog();
    const planned = planTile(grid, url, z, x, y, size);

    if (!planned) return null;

    const job = { ...planned, cog: decoding };

    const drawn = remote?.(job, [z, x, y], signal);

    if (drawn) return drawn;
    local.draw ??= resampler().draw;

    return local.draw(job, signal);
  };
};

/**
 * A loader of the engine's relief from the COG at `url` (its first sample, altitudes in metres): 256 × 256 values a
 * Web Mercator tile, NaN where it has none (the engine fills them), null outside it. Drawn in a worker of the map
 * through `remote` when it can, else in the page
 */
export const cogTerrainLoader = (
  url: string,
  crs: CrsLike | undefined,
  remote?: RemoteValues,
): ((z: number, x: number, y: number, signal: AbortSignal) => Promise<Float32Array | null>) => {
  const cog = opened(url, crs, false);
  const local: { draw?: ReturnType<typeof valuesResampler>['draw'] } = {};

  return async (z, x, y, signal) => {
    const { grid, decoding } = await cog();
    const planned = planTile(grid, url, z, x, y, 256);

    if (!planned) return null;

    const job = { ...planned, cog: decoding };

    const drawn = remote?.(job, [z, x, y], signal);

    if (drawn) return drawn;
    local.draw ??= valuesResampler().draw;

    return local.draw(job, signal);
  };
};
