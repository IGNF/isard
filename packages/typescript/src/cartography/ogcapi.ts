/**
 * The OGC APIs: a style's source from an OGC API - Tiles tileset (its metadata read by the services module,
 * `ogcTiles`). A vector tileset in another tile matrix set is named by a `regrid:` tile URL, written by the services
 * module, which whoever reads the tiles (the map's workers, through the vector tiles module) makes Web Mercator tiles
 * from (`isard_layers::vector_tiles::regrid`).
 */

import { servicesModule } from '../services/module.ts';
import { ogcTiles } from '../services/services.api.ts';

/** What `ogcSource` asks for: of a list of tilesets, the one in `tileMatrixSet` (its id, `'WorldCRS84Quad'`, or its
 * URI; default the one in Web Mercator, else the first) */
export interface OgcSourceOptions {
  tileMatrixSet?: string;
  /** A map tileset's tiles' side in pixels (default 256, OGC API - Tiles' WebMercatorQuad) */
  tileSize?: number;
  signal?: AbortSignal;
}

/** A style's source of a tileset (`ogcSource`): vector tiles, or images */
export type OgcSource =
  | { type: 'vector'; tiles: string[]; minzoom: number; maxzoom: number; attribution?: string }
  | { type: 'raster'; tiles: string[]; tileSize: number; minzoom: number; maxzoom: number; attribution?: string };

/**
 * A MapLibre style's source from an OGC API - Tiles tileset (`ogcTiles`), of the kind its metadata says: a vector
 * tileset a `{ type: 'vector', … }` source, a map tileset a `{ type: 'raster', tileSize, … }` one, drawn under the
 * vector layers into the same images (`tiles.raster()`). In a style's `sources`, given to `map.vectorTiles({ style })`.
 * `tileSize`: a map tileset's tiles' side in pixels (default 256, OGC API - Tiles' WebMercatorQuad). A vector tileset
 * in another tile matrix set (`tileMatrixSet`, a CRS built into isard: Lambert-93, UTM, the polar grids…) is redrawn as
 * Web Mercator tiles by the map's workers; a map tileset in another one is `ogcMapTiles`'
 */
export const ogcSource = async (
  url: string | URL,
  { signal, tileSize = 256, tileMatrixSet }: OgcSourceOptions = {},
): Promise<OgcSource> => {
  const {
    url: template,
    minZoom: minzoom,
    maxZoom: maxzoom,
    dataType,
    attribution,
    grid,
  } = await ogcTiles(String(url), { ...(signal ? { signal } : {}), ...(tileMatrixSet ? { tileMatrixSet } : {}) });
  const credit = attribution ? { attribution } : {};

  if (grid && dataType !== 'vector') {
    throw new Error(`isard: ${String(url)}: a map tileset in another grid than Web Mercator is ogcMapTiles'`);
  }
  if (grid) {
    // The source's URL and the map zooms its matrices span; refused if its CRS is not built in
    const services = await servicesModule();
    const source = JSON.parse(services.regriddedSource(template, JSON.stringify(grid))) as {
      tiles: string;
      minzoom: number;
      maxzoom: number;
    };

    return { type: 'vector', tiles: [source.tiles], minzoom: source.minzoom, maxzoom: source.maxzoom, ...credit };
  }

  return dataType === 'vector'
    ? { type: 'vector', tiles: [template], minzoom, maxzoom, ...credit }
    : { type: 'raster', tiles: [template], tileSize, minzoom, maxzoom, ...credit };
};
