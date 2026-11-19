/** A GeoPackage's tiles for the workers and the resampler (`gpkg://<file>/<table>/{z}/{x}/{y}`): its file read in place,
 * a tile found through its table's index on level and position (rows from the north). The rest of the file (its
 * contents, CRSs, grids and features) is read in the page (`cartography/geopackage.ts`) */

import { SqliteFile } from '../data/sqlite.ts';
import { Lru } from '../util/lru.ts';

/** The files opened, by URL: one reader (and its pages) per file in a page or worker */
const files = new Lru<string, SqliteFile>(16);

/** The SQLite file of a GeoPackage's URL (a `blob:` URL read whole), shared */
export const geoPackageFile = (url: string): SqliteFile => {
  const cached = files.get(url);

  if (cached) return cached;

  const file = SqliteFile.fromUrl(url);

  files.set(url, file);

  return file;
};

/** A tile's bytes from its table by level and position (rows from the north), undefined where there is none */
export const geoPackageTileOf = async (
  file: SqliteFile,
  table: string,
  z: number,
  x: number,
  y: number,
): Promise<Uint8Array<ArrayBuffer> | undefined> => {
  const data = (await file.first(table, ['zoom_level', 'tile_column', 'tile_row'], [z, x, y]))?.tile_data;

  return data instanceof Uint8Array ? new Uint8Array(data) : undefined;
};

/** A tile URL `gpkg://<file>/<table>/{z}/{x}/{y}` (its numbers in) read from its file; `false` for another URL */
export const geoPackageTile = (url: string): Promise<Uint8Array<ArrayBuffer> | undefined> | false => {
  const match = /^gpkg:\/\/(.+)\/([^/]+)\/(\d+)\/(\d+)\/(\d+)$/.exec(url);

  if (!match) return false;

  const [, file = '', table = '', z, x, y] = match;

  return geoPackageTileOf(geoPackageFile(file), decodeURIComponent(table), Number(z), Number(x), Number(y));
};
