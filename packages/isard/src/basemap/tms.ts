/**
 * The tile grid of an OGC 2D Tile Matrix Set (17-083r4, its JSON encoding), as OGC API - Tiles links it from a tileset
 * (`tiling-scheme`): its CRS, its matrices (cell size, origin, tile and matrix sizes), the tileset's limits in it, for
 * `addRaster({ url, grid })` and the map's reprojection into its own tiles.
 */
import type { TileGrid, TileMatrix } from './grid.ts';

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null;

/** A TMS's CRS: a URI, or an object naming one (`{ uri }`) */
const crsOf = (crs: unknown): string | undefined => {
  if (typeof crs === 'string') return crs;

  return isRecord(crs) && typeof crs.uri === 'string' ? crs.uri : undefined;
};

/** Whether a CRS URI has its latitude (or northing) first when a TMS lists no axes: EPSG's geographic CRSs */
const latitudeFirst = (crs: string, axes: unknown): boolean => {
  const first = Array.isArray(axes) && typeof axes[0] === 'string' ? axes[0] : undefined;

  if (first !== undefined) return /^(lat|latitude|n|north|northing)$/i.test(first);

  return /EPSG\/0\/4(326|258|171)$/i.test(crs);
};

/** A tileset's limits by matrix id (`tileMatrixSetLimits`): minimum column, row, maximum column, row */
const tmsLimits = (limits: unknown): Map<string, NonNullable<TileMatrix['limits']>> =>
  new Map(
    (Array.isArray(limits) ? limits : [])
      .filter(isRecord)
      .map((l) => [
        String(l.tileMatrix),
        [Number(l.minTileCol), Number(l.minTileRow), Number(l.maxTileCol), Number(l.maxTileRow)],
      ]),
  );

/**
 * The tile grid of a Tile Matrix Set's JSON, its matrices restricted to a tileset's `limits` when it has some. Throws
 * for what the map's grids cannot place: a matrix whose origin is not its top-left corner, or whose rows coalesce
 * tiles (`variableMatrixWidths`)
 */
export const parseTileMatrixSet = (tms: unknown, limits?: unknown): TileGrid => {
  if (!isRecord(tms) || !Array.isArray(tms.tileMatrices)) throw new Error('isard: not a tile matrix set');

  const name = typeof tms.id === 'string' ? tms.id : undefined;
  const crs = crsOf(tms.crs);

  if (!crs) throw new Error(`isard: the tile matrix set ${name ?? ''} names no CRS`);

  const swap = latitudeFirst(crs, tms.orderedAxes);
  const bounds = tmsLimits(limits);
  const matrices = tms.tileMatrices.filter(isRecord).map((m): TileMatrix => {
    const id = String(m.id);

    if (m.cornerOfOrigin !== undefined && m.cornerOfOrigin !== 'topLeft') {
      throw new Error(`isard: the tile matrix ${id} of ${name ?? ''}: its origin at its top left only`);
    }
    if (Array.isArray(m.variableMatrixWidths) && m.variableMatrixWidths.length > 0) {
      throw new Error(`isard: the tile matrix ${id} of ${name ?? ''}: tiles coalesced along its rows`);
    }

    const [a = 0, b = 0] = Array.isArray(m.pointOfOrigin) ? m.pointOfOrigin.map(Number) : [];
    const limit = bounds.get(id);

    return {
      id,
      resolution: Number(m.cellSize),
      origin: swap ? [b, a] : [a, b],
      tileWidth: Number(m.tileWidth ?? 256),
      tileHeight: Number(m.tileHeight ?? 256),
      matrixWidth: Number(m.matrixWidth ?? Infinity),
      matrixHeight: Number(m.matrixHeight ?? Infinity),
      ...(limit ? { limits: limit } : {}),
    };
  });

  return {
    crs,
    // A tileset's limits leave out the matrices it does not have
    matrices: bounds.size > 0 ? matrices.filter((m) => bounds.has(String(m.id))) : matrices,
    ...(name ? { name } : {}),
  };
};
