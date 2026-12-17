/**
 * Rasters in another tile grid, the loading half: a WMTS-like tile matrix set in any CRS (Lambert-93, UTM, longitudes
 * and latitudes…), or a WMS asked for a box in that CRS, reprojected into the Web Mercator tiles the engine draws.
 * Each Mercator tile is planned by the reprojection module (`bindings/reprojection` on
 * `isard_layers::xyz::reprojection`: the source tiles it spans, and where 17 × 17 of its points fall in their mosaic),
 * those points projected by the geodesy module; the GPU draws the tile from its sources' mosaic. That module's bytes are embedded in the package
 * (`wasm/isard_reprojection_wasm.js`) and compiled with the first grid resolved (`reprojectionModule()`), so that a map
 * without a raster of another grid never pays for them; the page's alone, as the map module. The sources are fetched
 * and laid into a mosaic (`resample.ts`) by a worker of the map, or in the page without workers. Until the engine plans
 * the tiles it wants itself (slice 13.3).
 */
import {
  type ApplicationCrs,
  type Crs,
  type CrsLike,
  forwardMany,
  getCrs,
  inverseMany,
} from '../geodesy/geodesy.api.ts';
import { bytesOfBase64 } from '../util/base64.ts';
import { initSync, TileReprojection } from '../wasm/isard_reprojection.js';
import embedded from '../wasm/isard_reprojection_wasm.js';
import { type Job, type Mosaic, type Placed, resampler } from './resample.ts';

/** One level of a `TileGrid`, as the reprojection takes it (most fields optional); a `TileMatrix` read by the services
 * module (`wmtsGrid`, `ogcMapTiles`, `parseTileMatrixSet`) is one, written here for the same reason as `TileGrid` */
export interface TileGridMatrix {
  /** What replaces {z} in the URL (the `TILEMATRIX` of a WMTS; default the index of the matrix in the grid) */
  id?: string | number;
  /** Size of a pixel, CRS units (WMTS: its `ScaleDenominator` × 0.00028 m, in CRS units) */
  resolution: number;
  /** Height of a pixel, CRS units, where it is not square (a GeoTIFF's in longitudes and latitudes far from the
   * equator; default `resolution`) */
  resolutionY?: number;
  /** Top-left corner of the tile (0, 0), CRS units (x east, y north) */
  origin: [x: number, y: number];
  /** Size of a tile, pixels (default 256) */
  tileWidth?: number;
  tileHeight?: number;
  /** Tiles across and down (default unbounded) */
  matrixWidth?: number;
  matrixHeight?: number;
  /** The tiles the source has (a WMTS's `TileMatrixLimits`), inclusive: none is asked for outside */
  limits?: [minCol: number, minRow: number, maxCol: number, maxRow: number];
}

/**
 * A raster's tile grid in a CRS of its own, reprojected into Web Mercator by the map: `matrices` for tiles ({z}, {x},
 * {y} in the URL: matrix, column, row, rows from the north), none for a WMS whose URL has `{bbox}` (the box of each
 * Mercator tile in that CRS: minimum x, minimum y, maximum x, maximum y, asked for at the tile's size). A
 * `TileMatrixSet` read by the services module (`wmtsGrid`, `ogcMapTiles`) is one; written here, not imported from
 * `services.api.ts`, until the engine plans the tiles itself (slice 13.3)
 */
export interface TileGrid {
  /** `'EPSG:2154'`, another built-in or registered name, or an object with `forward` and `inverse` (proj4's) */
  crs: CrsLike;
  /** The levels of the grid, in any order */
  matrices?: TileGridMatrix[];
  /** Longitudes and latitudes the source covers (west, south, east, north): nothing is asked for outside */
  bounds?: [west: number, south: number, east: number, north: number];
  /** Identifier of the tile matrix set (a WMTS's `TILEMATRIXSET`), for the helpers that write the URL */
  name?: string;
}

/** Whether the reprojection module is instantiated */
const state = { ready: false };

/** The reprojection module ready: compiled from the package's bytes the first time, on the page */
const reprojectionModule = (): void => {
  if (state.ready) return;
  if (embedded === undefined) throw new Error("isard: the reprojection module is the page's, not a worker's");
  initSync({ module: new WebAssembly.Module(bytesOfBase64(embedded)) });
  state.ready = true;
};

/** Numbers given to the reprojection module for each matrix (`bindings/reprojection/src/lib.rs`) */
const MATRIX_NUMBERS = 12;

/** A source tile of a plan, as the reprojection module writes it: its matrix's identifier (none for a WMS's image), its column
 * and row */
interface PlannedSource extends Placed {
  id?: string;
  col: number;
  row: number;
}

/** A grid ready to plan tiles: its CRS and its conversions of a batch of points in place, its plans made by the
 * reprojection module */
export interface Resolved {
  crs: Crs | ApplicationCrs;
  forward: (points: Float64Array) => void;
  inverse: (points: Float64Array) => void;
  plan: TileReprojection;
  /** Its levels, as the grid gave them (none for the equirectangular preset, whose levels are the reprojection module's) */
  matrices: TileGridMatrix[];
  bounds: [number, number, number, number] | undefined;
  /** The source of tile `col`, `row` of matrix `id` (a COG's: a range of its file), undefined where there is none; by
   * default the URL template's */
  tile?: (id: string, col: number, row: number) => Omit<Placed, 'x' | 'y' | 'w' | 'h'> | undefined;
}

/** A CRS's conversions of a batch of points in place, as the reprojection module calls them */
const conversions = (crs: Crs | ApplicationCrs) => ({
  crs,
  forward: (points: Float64Array) => forwardMany(crs, points),
  inverse: (points: Float64Array) => inverseMany(crs, points),
});

/** A tile grid ready to plan tiles */
export const resolveGrid = (grid: TileGrid): Resolved => {
  reprojectionModule();

  const crs = conversions(getCrs(grid.crs));
  const matrices = grid.matrices ?? [];
  const numbers = new Float64Array(matrices.length * MATRIX_NUMBERS);

  matrices.forEach((m, i) => {
    const [l0, r0, l1, r1] = m.limits ?? [Number.NaN, Number.NaN, Number.NaN, Number.NaN];
    const { resolution, origin } = m;
    const [width, height] = [m.matrixWidth ?? Infinity, m.matrixHeight ?? Infinity];
    const tile = [m.tileWidth ?? 256, m.tileHeight ?? 256];

    numbers.set(
      [resolution, m.resolutionY ?? resolution, ...origin, ...tile, width, height, l0, r0, l1, r1],
      i * MATRIX_NUMBERS,
    );
  });

  const ids = matrices.map((m, i) => String(m.id ?? i));
  const bounds = grid.bounds ? new Float64Array(grid.bounds) : undefined;

  return { ...crs, plan: new TileReprojection(ids, numbers, bounds, crs.forward), matrices, bounds: grid.bounds };
};

/** Tiles in longitudes and latitudes, two 256-pixel tiles side by side at level 0, rows from the north (NASA's Trek,
 * WorldCRS84Quad), levels `minLevel` to `maxLevel` ({z} is the level), ready to plan tiles */
export const equirectangularGrid = (minLevel: number, maxLevel: number): Resolved => {
  reprojectionModule();

  const crs = conversions(getCrs('EPSG:4326'));

  return {
    ...crs,
    plan: TileReprojection.equirectangular(minLevel, maxLevel, crs.forward),
    matrices: [],
    bounds: undefined,
  };
};

/** A plan of the reprojection module as the drawing takes it, the grid's own tiles (a COG's ranges) in it; null for none */
const job = (g: Resolved, planned: (Omit<Job, 'sources'> & { sources: PlannedSource[] }) | undefined): Job | null => {
  if (!planned) return null;

  const { tile } = g;

  if (!tile) return planned;

  const sources = planned.sources.flatMap(({ id = '', col, row, x, y, w, h }): Placed[] => {
    const found = tile(id, col, row);

    return found ? [{ ...found, x, y, w, h }] : [];
  });

  return { ...planned, sources };
};

/**
 * The plan of Mercator tile `z`/`x`/`y` (`size` pixels a side) from a source of URL template `url` in grid `g`; null
 * where the source has nothing
 */
export const planTile = (g: Resolved, url: string, z: number, x: number, y: number, size: number): Job | null =>
  job(g, g.plan.planTile(url, z, x, y, size, g.forward));

/** The plan of a polar cap's image (`pole` 0 the north, 1 the south; `size` pixels a side) from a source of URL
 * template `url` in grid `g`; null where the source does not reach past Web Mercator's tiles */
export const planCap = (g: Resolved, url: string, pole: 0 | 1, size: number): Job | null =>
  job(g, g.plan.planCap(url, pole, size, g.forward));

/**
 * The map zooms a grid's matrices span (the pixel size of the finest and of the coarsest, two levels coarser, where
 * the tiles still fit a mosaic), measured at the middle of its bounds, or of its coarsest matrix
 */
export const gridZooms = (g: Resolved): { minZoom: number; maxZoom: number } => {
  const [minZoom = 0, maxZoom = 19] = g.plan.zooms(g.forward, g.inverse);

  return { minZoom, maxZoom };
};

/** The mosaic of Mercator tile `z`/`x`/`y`, null where the source has nothing; rejects on errors */
type Draw = (z: number, x: number, y: number, signal: AbortSignal) => Promise<Mosaic | null>;

/** The mosaic of a polar cap (`pole` 0 the north, 1 the south) at `size` pixels a side, null where the source has
 * nothing there; rejects on errors */
export type CapDraw = (pole: number, size: number, signal: AbortSignal) => Promise<Mosaic | null>;

/** A planned tile's sources laid into its mosaic in a worker; undefined when the map has no workers (in the page) */
export type RemoteReprojection = (
  job: Job,
  tile: [z: number, x: number, y: number],
  signal: AbortSignal,
) => Promise<ImageBitmap | null> | undefined;

/**
 * A raster loader of Web Mercator tiles of `size` pixels from a source of URL template `url` in tile grid `grid`:
 * planned here, their sources laid into a mosaic in a worker of the map through `remote` when it can, else in the page
 */
export const gridLoader = (url: string, grid: Resolved, size: number, remote?: RemoteReprojection): Draw => {
  const draw = drawer(remote);

  return async (z, x, y, signal) => {
    const planned = planTile(grid, url, z, x, y, size);

    return planned ? draw(planned, [z, x, y], signal) : null;
  };
};

/** The polar caps of a source of URL template `url` in tile grid `grid`, as `gridLoader` draws its tiles; undefined
 * where its bounds reach neither pole's cap */
export const gridCaps = (url: string, grid: Resolved, remote?: RemoteReprojection): CapDraw | undefined => {
  if (!grid.plan.hasCaps()) return undefined;

  const draw = drawer(remote);

  return async (pole, size, signal) => {
    const planned = planCap(grid, url, pole === 0 ? 0 : 1, size);

    return planned ? draw(planned, [-1, pole, 0], signal) : null;
  };
};

/** Lays a planned image's sources into its mosaic in a worker of the map through `remote` when it can, else in the
 * page */
export const drawer = (remote: RemoteReprojection | undefined) => {
  let local: ReturnType<typeof resampler>['draw'] | undefined;

  return async (job: Job, key: [number, number, number], signal: AbortSignal): Promise<Mosaic | null> => {
    const remoteImage = remote?.(job, key, signal);

    if (!remoteImage) local ??= resampler().draw;

    const image = await (remoteImage ?? local?.(job, signal));

    return image ? { image, mesh: job.mesh } : null;
  };
};
