/**
 * A tile grid of another CRS than Web Mercator as the page describes it (`TileGrid`), and the map zooms it spans
 * (`gridZooms`), asked of the reprojection module (`bindings/reprojection` on `isard_layers::xyz::reprojection`) with
 * its points projected by the geodesy module: those of a vector tileset in another tile matrix set (`ogcapi.ts`).
 * A raster of another grid is planned by the engine (`isard_engine::raster::Grid`, `addRaster`'s `grid`). The
 * module's bytes are embedded in the package (`wasm/isard_reprojection_wasm.js`) and compiled with the first such grid
 * resolved (`reprojectionModule()`), the page's alone.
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

/** @internal One level of a `TileGrid`, as the page describes it (most fields optional); a `TileMatrix` of the
 * services module is one */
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
 * @internal A tile grid as the page describes it and the workers read a vector source in another grid
 * (`regrid.ts`): a `TileMatrixSet` whose CRS may be the application's object; until slice 13.5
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

/** A grid resolved: its CRS and its conversions of a batch of points in place, its levels in the reprojection
 * module */
export interface Resolved {
  crs: Crs | ApplicationCrs;
  forward: (points: Float64Array) => void;
  inverse: (points: Float64Array) => void;
  plan: TileReprojection;
  /** Its levels, as the grid gave them */
  matrices: TileGridMatrix[];
  bounds: [number, number, number, number] | undefined;
}

/** A CRS's conversions of a batch of points in place, as the reprojection module calls them */
const conversions = (crs: Crs | ApplicationCrs) => ({
  crs,
  forward: (points: Float64Array) => forwardMany(crs, points),
  inverse: (points: Float64Array) => inverseMany(crs, points),
});

/** A tile grid resolved */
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

/**
 * The map zooms a grid's matrices span (the pixel size of the finest and of the coarsest, two levels coarser, where
 * the tiles still fit a mosaic), measured at the middle of its bounds, or of its coarsest matrix
 */
export const gridZooms = (g: Resolved): { minZoom: number; maxZoom: number } => {
  const [minZoom = 0, maxZoom = 19] = g.plan.zooms(g.forward, g.inverse);

  return { minZoom, maxZoom };
};
