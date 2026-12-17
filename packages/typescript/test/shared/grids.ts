import type { TileGrid } from '../../src/cartography/grid.ts';

/** Tiles in longitudes and latitudes as `addRaster` and `regridTiles` take them (`WorldCRS84Quad`: two tiles at level
 * 0), levels `min` to `max`, over `bounds` if given */
export const lonLatGrid = (min: number, max: number, bounds?: [number, number, number, number]): TileGrid => ({
  crs: 'EPSG:4326',
  matrices: Array.from({ length: max - min + 1 }, (_, i) => ({
    id: min + i,
    resolution: 180 / 256 / 2 ** (min + i),
    origin: [-180, 90] as [number, number],
    matrixWidth: 2 ** (min + i + 1),
    matrixHeight: 2 ** (min + i),
  })),
  ...(bounds ? { bounds } : {}),
});
