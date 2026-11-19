/** Tiles named by a URL of a file that holds them (`pmtiles://`, `mbtiles://`, `gpkg://`), read from it */

import { geoPackageTile } from './geopackage-tiles.ts';
import { mbtilesTile } from './mbtiles.ts';
import { pmtilesTile } from './pmtiles.ts';

/** A tile of a PMTiles archive, an MBTiles file or a GeoPackage, by its URL: its bytes, undefined where the file has
 * none; `false` for a URL of none of them (fetched as it is) */
export const archivedTile = (url: string, signal?: AbortSignal): Promise<Uint8Array<ArrayBuffer> | undefined> | false =>
  pmtilesTile(url, signal) || mbtilesTile(url, signal) || geoPackageTile(url);
