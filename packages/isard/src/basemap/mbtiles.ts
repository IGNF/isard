/**
 * MBTiles (#267): tiles carried in a SQLite file, read in place (`data/sqlite.ts`) by range requests of its URL, in the
 * page or in a worker. Its `metadata` (name, format, bounds, zooms, the vector tiles' layers), and its tiles by their
 * level and position: the `tiles` table, or the `map` and `images` tables a deduplicated file keeps them in, found
 * through their indexes. Rows counted from the south (TMS), as the format says; gzipped vector tiles ungzipped. A
 * tile URL `mbtiles://<file>/{z}/{x}/{y}` names a tile for the workers, as `pmtiles://` does.
 */

import { SqliteFile, type SqlValue } from '../data/sqlite.ts';
import { isRecord } from '../util/guards.ts';
import { Lru } from '../util/lru.ts';

/** An MBTiles file read in place */
export interface Mbtiles {
  /** Its `metadata` table, by name */
  metadata(): Promise<Record<string, string>>;
  /** A tile's bytes (ungzipped), undefined where the file has none */
  tile(z: number, x: number, y: number, signal?: AbortSignal): Promise<Uint8Array<ArrayBuffer> | undefined>;
}

const POSITION = ['zoom_level', 'tile_column', 'tile_row'];

/** Bytes ungzipped if they are gzipped (a vector tile in its file) */
const gunzipped = async (bytes: Uint8Array): Promise<Uint8Array<ArrayBuffer>> => {
  const copy = new Uint8Array(bytes);

  if (copy[0] !== 0x1f || copy[1] !== 0x8b) return copy;

  const stream = new Blob([copy]).stream().pipeThrough(new DecompressionStream('gzip'));

  return new Uint8Array(await new Response(stream).arrayBuffer());
};

const isBytes = (value: SqlValue | undefined): value is Uint8Array => value instanceof Uint8Array;

/** An MBTiles file of a `SqliteFile` */
export const mbtilesOf = (file: SqliteFile): Mbtiles => {
  const tables = file.schema().then((schema) => new Set(schema.filter((e) => e.type === 'table').map((e) => e.name)));

  return {
    metadata: async () => {
      const out: Record<string, string> = {};

      for await (const { name, value } of file.records('metadata')) {
        if (typeof name === 'string') out[name] = String(value ?? '');
      }

      return out;
    },
    tile: async (z, x, y, signal) => {
      // Rows from the south
      const position = [z, x, 2 ** z - 1 - y];
      const deduplicated = (await tables).has('map') && (await tables).has('images');
      const data = deduplicated
        ? await file.first('map', POSITION, position).then(async (entry) => {
            const id = entry?.tile_id;

            return id === undefined || id === null
              ? undefined
              : (await file.first('images', ['tile_id'], [id]))?.tile_data;
          })
        : (await file.first('tiles', POSITION, position))?.tile_data;

      signal?.throwIfAborted();

      return isBytes(data) ? gunzipped(data) : undefined;
    },
  };
};

/** The files opened, by URL: one reader (and its pages) per file in a page or worker */
const files = new Lru<string, Mbtiles>(16);

/** The reader of an MBTiles file's URL (without `mbtiles://`), shared */
export const mbtiles = (url: string): Mbtiles => {
  const cached = files.get(url);

  if (cached) return cached;

  const file = mbtilesOf(SqliteFile.fromUrl(url));

  files.set(url, file);

  return file;
};

/** The URL of the page (or of the worker); undefined out of a browser */
const pageUrl = (): string | undefined => {
  const location: unknown = Reflect.get(globalThis, 'location');

  return isRecord(location) && typeof location.href === 'string' ? location.href : undefined;
};

/** The file URL of an `mbtiles://` URL, absolute (relative to the page), or undefined for another URL */
export const mbtilesUrl = (url: string, base?: string): string | undefined => {
  if (!url.startsWith('mbtiles://')) return undefined;

  const inner = url.slice('mbtiles://'.length);
  const from = base ?? pageUrl();

  try {
    return from ? new URL(inner, from).href : inner;
  } catch {
    return inner;
  }
};

/** A tile URL `mbtiles://<file>/{z}/{x}/{y}` (its numbers in) read from its file: its bytes, undefined where there is
 * none; `false` for a URL that is not one */
export const mbtilesTile = (
  url: string,
  signal?: AbortSignal,
): Promise<Uint8Array<ArrayBuffer> | undefined> | false => {
  const match = /^mbtiles:\/\/(.+)\/(\d+)\/(\d+)\/(\d+)$/.exec(url);

  if (!match) return false;

  const [, file = '', z, x, y] = match;

  return mbtiles(file).tile(Number(z), Number(x), Number(y), signal);
};
