/**
 * The tile grid of a WMTS layer, from the service's capabilities read by the services module (`wmtsCapabilities`,
 * `isard-services::catalog::wmts`): its tile matrix set (CRS, levels, origin, tile sizes), the layer's limits in it and
 * its extent, for `addRaster({ url, grid })`.
 */

import { isGeographic } from '../geodesy/crs.ts';
import { epsgCode } from '../geodesy/geodesy.api.ts';
import { parseWmtsCapabilities, type WmtsCapabilities, wmtsCapabilities } from '../services/services.api.ts';
import { METRES_PER_DEGREE } from '../util/geo.ts';
import type { TileGrid, TileMatrix } from './grid.ts';

/** The size of a pixel by which WMTS turns scale denominators into resolutions, metres */
const PIXEL = 0.00028;

/**
 * The tile grid of `layer` in a WMTS's capabilities: its tile matrix set `matrixSet` (default the layer's first), with
 * the layer's tile limits and longitude-latitude extent. Throws if the layer or the set is missing
 */
export const wmtsGridOf = (capabilities: WmtsCapabilities, layer: string, matrixSet?: string): TileGrid => {
  const entry = capabilities.layers.find((l) => l.identifier === layer);

  if (!entry) throw new Error(`isard: no WMTS layer ${layer}`);

  const link = matrixSet === undefined ? entry.links[0] : entry.links.find((l) => l.matrixSet === matrixSet);
  const set = link && capabilities.matrixSets.find((s) => s.identifier === link.matrixSet);

  if (!link || !set) throw new Error(`isard: no tile matrix set ${matrixSet ?? ''} for the WMTS layer ${layer}`);

  const geographic = isGeographic(set.crs);
  // EPSG's geographic CRSs have their latitude first (CRS:84 and the IGN's WGS84G do not)
  const latFirst = geographic && epsgCode(set.crs) === 4326 && /EPSG/i.test(set.crs);
  // Metres per degree, as WMTS counts the scale of a grid in degrees (OGC 07-057r7, 6.1)
  const unit = geographic ? METRES_PER_DEGREE : 1;
  const limits = new Map(
    link.limits.map((l): [string, TileMatrix['limits']] => [l.matrix, [l.minCol, l.minRow, l.maxCol, l.maxRow]]),
  );
  const matrices = set.matrices.map((m): TileMatrix => {
    const [a, b] = m.topLeft;
    const limit = limits.get(m.identifier);

    return {
      id: m.identifier,
      resolution: (m.scaleDenominator * PIXEL) / unit,
      origin: latFirst ? [b, a] : [a, b],
      tileWidth: m.tileWidth ?? 256,
      tileHeight: m.tileHeight ?? 256,
      matrixWidth: m.matrixWidth ?? Infinity,
      matrixHeight: m.matrixHeight ?? Infinity,
      ...(limit ? { limits: limit } : {}),
    };
  });

  return {
    crs: set.crs,
    // A layer's limits leave out the matrices it does not have
    matrices: limits.size > 0 ? matrices.filter((m) => limits.has(String(m.id))) : matrices,
    name: set.identifier,
    ...(entry.bounds ? { bounds: entry.bounds } : {}),
  };
};

/** The tile grid of `layer` in the capabilities document `xml`, read as `wmtsGrid` reads them */
export const parseWmtsGrid = async (xml: string, layer: string, matrixSet?: string): Promise<TileGrid> =>
  wmtsGridOf(await parseWmtsCapabilities(xml), layer, matrixSet);

/**
 * The tile grid of a WMTS layer, from the service's capabilities at `capabilities` (fetched with CORS), for
 * `addRaster`: `await wmtsGrid('https://…/wmts?SERVICE=WMTS&REQUEST=GetCapabilities', 'LAYER', 'MATRIXSET')`. The
 * raster's URL writes the matrix set, {z} for the matrix, {x} and {y} for the column and the row
 */
export const wmtsGrid = async (
  capabilities: string | URL,
  layer: string,
  matrixSet?: string,
  options: { signal?: AbortSignal } = {},
): Promise<TileGrid> => wmtsGridOf(await wmtsCapabilities(String(capabilities), options), layer, matrixSet);
