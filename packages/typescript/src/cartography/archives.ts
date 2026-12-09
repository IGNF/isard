/**
 * Files that hold tiles, read by the vector tiles module (`isard-layers`' `xyz::archive`, in the page or in a worker
 * alike): a PMTiles archive (`pmtiles://<archive>`) or an MBTiles file (`mbtiles://<file>`), read in place by range
 * requests. A tile URL `pmtiles://<archive>/{z}/{x}/{y}` names a tile of it, as MapLibre's protocol does; GeoPackage
 * tiles (`gpkg://`) are read by `geopackage-tiles.ts`.
 */

import { loadVectorTilesModule, moduleDownload } from '../decoding/basemap/module.ts';
import type { Priority } from '../decoding/basemap/protocol.ts';
import { isRecord } from '../util/guards.ts';
import { describeArchive, downloadTile } from '../wasm/isard_vector_tiles.js';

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

/** A `pmtiles://` or `mbtiles://` URL with its file's URL made absolute (relative to `base`, the page by default), as
 * the workers need it; undefined for another URL */
export const archiveUrl = (url: string, base?: string): string | undefined => {
  const scheme = ['pmtiles://', 'mbtiles://'].find((prefix) => url.startsWith(prefix));

  if (!scheme) return undefined;

  const inner = url.slice(scheme.length);
  const from = base ?? pageUrl();

  try {
    return scheme + (from ? new URL(inner, from).href : inner);
  } catch {
    return scheme + inner;
  }
};

/** Whether a URL names a tile of a PMTiles archive or an MBTiles file */
export const isArchiveUrl = (url: string): boolean => url.startsWith('pmtiles://') || url.startsWith('mbtiles://');

/** The bytes of the tile at `url` (an archive's, decompressed, or downloaded), undefined where there is none */
export const tileBytes = (
  url: string,
  priority: Priority = 'auto',
  signal?: AbortSignal,
): Promise<Uint8Array<ArrayBuffer> | undefined> => {
  const controller = new AbortController();

  signal?.addEventListener('abort', () => controller.abort(), { once: true });

  return moduleDownload(url, controller, (aborted) => downloadTile(url, priority, aborted));
};

/** What the file at `url` (`pmtiles://…` or `mbtiles://…`, absolute) holds */
export const archiveDescription = async (url: string): Promise<ArchiveDescription> => {
  if (!(await loadVectorTilesModule())) throw new Error(`isard: ${url}: no vector tiles module to read it`);

  const { tileType, minZoom, maxZoom, metadata } = await describeArchive(url);
  const parsed: unknown = JSON.parse(metadata);

  return { tileType, minZoom, maxZoom, metadata: isRecord(parsed) ? parsed : {} };
};
