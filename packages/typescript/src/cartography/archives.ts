/**
 * Files that hold tiles, read by the archives module (`isard_archives_bg.wasm`, `bindings/archives`: `isard-layers`'
 * `xyz::archive`, in the page or in a worker alike), loaded beside the vector tiles module with the first file: a
 * PMTiles archive (`pmtiles://<archive>`) or an MBTiles file (`mbtiles://<file>`), read in place by range requests. A
 * tile URL `pmtiles://<archive>/{z}/{x}/{y}` names a tile of it, as MapLibre's protocol does; GeoPackage tiles
 * (`gpkg://`) are read by `geopackage-tiles.ts`, a NITF image's (`nitf://`) by the NITF module (`nitf.ts`).
 */

import type { Priority } from '../decoding/basemap/protocol.ts';
import { isRecord } from '../util/guards.ts';
import initArchives, {
  __wbg_reset_state,
  describeArchive,
  readArchiveTile,
  setRequestHeaders,
  setUrlCheck,
} from '../wasm/isard_archives.js';
import { moduleBeside } from './module-beside.ts';

/** The archives module, loaded once, with the page's request rules */
const archives = moduleBeside({
  file: 'isard_archives_bg.wasm',
  init: initArchives,
  reset: __wbg_reset_state,
  setRequestHeaders,
  setUrlCheck,
});

/** The page's request rules given to the archives module when they change, once it is loaded */
export const sendRulesToArchives = archives.sendRules;

/** A call of the archives module, loaded first */
/** @internal */
export const withArchives = archives.call;

/** What a file of tiles holds, as its header or metadata says */
export interface ArchiveDescription {
  /** What its tiles are: `mvt` (vector tiles), `png`, `jpeg`, `webp`, `avif` or `unknown` */
  tileType: string;
  minZoom: number;
  maxZoom: number;
  /** Its JSON metadata (`vector_layers`, `attribution`, `name`…): a PMTiles archive's own, an MBTiles file's
   * `metadata` table as strings */
  metadata: Record<string, unknown>;
}

/** The URL of the page (or of the worker); undefined out of a browser */
const pageUrl = (): string | undefined => {
  const location: unknown = Reflect.get(globalThis, 'location');

  return isRecord(location) && typeof location.href === 'string' ? location.href : undefined;
};

/** A file's URL made absolute (relative to `base`, the page by default), as the workers need it */
export const absoluteUrl = (url: string, base?: string): string => {
  const from = base ?? pageUrl();

  try {
    return from ? new URL(url, from).href : url;
  } catch {
    return url;
  }
};

/** A `pmtiles://` or `mbtiles://` URL with its file's URL made absolute (relative to `base`, the page by default), as
 * the workers need it; undefined for another URL */
export const archiveUrl = (url: string, base?: string): string | undefined => {
  const scheme = ['pmtiles://', 'mbtiles://'].find((prefix) => url.startsWith(prefix));

  if (!scheme) return undefined;

  return scheme + absoluteUrl(url.slice(scheme.length), base);
};

/** Whether a URL names a tile of a PMTiles archive or an MBTiles file */
export const isArchiveUrl = (url: string): boolean => url.startsWith('pmtiles://') || url.startsWith('mbtiles://');

/** The bytes of the tile at `url` (`pmtiles://…/{z}/{x}/{y}` or `mbtiles://…`), decompressed, undefined where its file
 * has none */
export const tileBytes = (
  url: string,
  priority: Priority = 'auto',
  signal?: AbortSignal,
): Promise<Uint8Array<ArrayBuffer> | undefined> =>
  withArchives(url, () => readArchiveTile(url, priority, signal ?? new AbortController().signal));

/** What the file at `url` (`pmtiles://…` or `mbtiles://…`, absolute) holds */
export const archiveDescription = async (url: string): Promise<ArchiveDescription> => {
  const { tileType, minZoom, maxZoom, metadata } = await withArchives(url, () => describeArchive(url));
  const parsed: unknown = JSON.parse(metadata);

  return { tileType, minZoom, maxZoom, metadata: isRecord(parsed) ? parsed : {} };
};
