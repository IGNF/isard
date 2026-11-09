/** Where a raster layer's tiles come from: a PMTiles archive, Web Mercator tiles, or tiles reprojected from a grid. */

import { cogRasterLoader, isCog } from '../basemap/cogloader.ts';
import {
  type CapDraw,
  equirectangularGrid,
  gridCaps,
  gridLoader,
  gridZooms,
  type RemoteReprojection,
  resolveGrid,
} from '../basemap/grid.ts';
import { pmtilesRasterLoader } from '../basemap/pmtileslayer.ts';
import type { RasterOptions } from '../types.ts';

/** The loader of a raster layer's tiles (none: the engine fetches them) and its zooms, in Web Mercator levels; its
 * polar caps' when its grid reaches past Web Mercator's tiles (longitudes and latitudes, a polar grid) */
export interface RasterSource {
  loader: RasterOptions['loader'];
  minZoom: number;
  maxZoom: number;
  caps?: CapDraw | undefined;
}

/** The loader of a raster layer's tiles and its zooms; `remote` reprojects in the workers */
export const rasterSource = (options: RasterOptions, remote: RemoteReprojection): RasterSource => {
  const { url, grid = 'mercator', size } = options;
  const { minZoom = 0, maxZoom = 19 } = options;
  // A Cloud-Optimized GeoTIFF: its tiles read by range requests, reprojected from its grid
  if (!options.loader && isCog(url)) {
    return { loader: cogRasterLoader(url, options, size ?? 256, remote), minZoom, maxZoom };
  }

  // A PMTiles archive (`pmtiles://…`): its tiles read by range requests
  const loader = options.loader ?? pmtilesRasterLoader(url, size ?? 256);

  if (grid === 'mercator' || loader) return { loader, minZoom, maxZoom };
  if (grid === 'equirectangular') {
    // `minZoom` and `maxZoom` are levels of the source: its level n has the pixel size of Mercator level n + 1 at the
    // equator
    const resolved = resolveGrid(equirectangularGrid(minZoom, maxZoom));

    return {
      loader: gridLoader(url, resolved, size ?? 256, remote),
      minZoom: minZoom + 1,
      maxZoom: maxZoom + 1,
      caps: gridCaps(url, resolved, remote),
    };
  }

  const resolved = resolveGrid(grid);
  const zooms = gridZooms(resolved);

  return {
    loader: gridLoader(url, resolved, size ?? 256, remote),
    minZoom: options.minZoom ?? zooms.minZoom,
    maxZoom: options.maxZoom ?? zooms.maxZoom,
    caps: gridCaps(url, resolved, remote),
  };
};
