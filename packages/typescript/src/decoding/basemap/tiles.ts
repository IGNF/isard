/** The state a basemap worker shares among its jobs: the renderers (a style's layers over a source), the decoded vector
 * tiles it keeps, the requests in progress */

import { tileBytes as archivedTileBytes, isArchiveUrl } from '../../cartography/archives.ts';
import { isRegriddedTile, regriddedTile } from '../../cartography/regrid.ts';
import { decode, decodedBytes, type TileLayer } from '../../data/mvt.ts';
import type { StyleLayer } from '../../style/vectorstyle.ts';
import { Lru } from '../../util/lru.ts';
import type { VectorTile } from '../../wasm/isard_vector_tiles.js';
import { downloadTile } from '../../wasm/isard_vector_tiles.js';
import { loadVectorTilesModule, moduleDownload, recoverFromTrap, vectorTilesModule } from './module.ts';
import type { Priority } from './protocol.ts';

export interface Renderer {
  tiles: string;
  maxzoom: number;
  layers: StyleLayer[];
}

export const renderers = new Map<string, Renderer>();
/** Megabytes of decoded tiles kept by the pool, shared among its workers (a vector tile always goes to the same
 * worker); fewer at a lower quality (`QualitySettings.cachedMegabytes`). Counted in bytes, not tiles: a tile of a
 * city's middle takes some 4 MB of a worker's heap, of a village under 1 */
const CACHE_MB = 192;
/** The least a worker keeps (megabytes): a few tiles of a city, those its jobs share as they come */
const MIN_SHARE_MB = 16;
/** Decoded tiles by URL, each weighed once decoded by the heap it takes (`decodedBytes`) and the bytes it was read from
 * (`tileBytes`); this worker's share of them (bytes), set by the renderers */
export const cache = new Lru<string, Promise<Map<string, TileLayer> | undefined>>(CACHE_MB << 20, (evicted) => {
  void evicted.then(
    (layers) => layers && freePlacingRead(layers),
    () => undefined,
  );
});

/** The bytes of decoded tiles one worker of `workers` keeps, of the pool's `cached` megabytes */
export const cacheShare = (workers: number, cached = CACHE_MB): number =>
  Math.max(MIN_SHARE_MB, Math.ceil(cached / Math.max(1, workers))) << 20;
/** Requests in progress, and those of them aborted (both forgotten once answered) */
export const active = new Set<number>();
export const aborted = new Set<number>();

/** The vector tiles downloading, by URL: their abort, and the jobs waiting on them (`undefined`: a job that does not
 * say which it is, never aborted) */
const downloads = new Map<string, { controller: AbortController; jobs: Set<number | undefined> }>();

/** A job aborted: the downloads it alone was waiting on aborted too (a tile another job waits on goes on) */
export const abortDownloads = (job: number): void => {
  downloads.forEach(({ controller, jobs }) => {
    if (jobs.delete(job) && jobs.size === 0) controller.abort();
  });
};

/** The bytes each decoded tile was read from: the vector tiles module prepares a tile from them (`geometry.ts`) */
export const tileBytes = new WeakMap<Map<string, TileLayer>, Uint8Array>();

/** The layers of a tile this worker places things from (`city/worker/placed.ts`, added by its first job of them): the
 * module's reading of them kept with each tile read (`placingReads`) */
export const placingLayers = new Set<string>();

/** The module's reading of a decoded tile's layers in `placingLayers` (`VectorTile`, its layers `names`), by the
 * module's instance it lives in; freed when the tile leaves the cache */
export const placingReads = new WeakMap<
  Map<string, TileLayer>,
  { read: VectorTile; names: readonly string[]; instance: number }
>();

/** Frees the module's reading kept with a decoded tile, if its instance still runs (a trap took the others) */
export const freePlacingRead = (layers: Map<string, TileLayer>): void => {
  const kept = placingReads.get(layers);

  if (kept?.instance === vectorTilesModule.instance) kept.read.free();
  placingReads.delete(layers);
};

/** A tile's bytes decoded, its weight in the cache the decoded tile and its bytes both, the module's reading of its
 * placing layers kept with it */
const weighed = (url: string, bytes: Uint8Array): Map<string, TileLayer> => {
  const names = [...placingLayers];
  let kept: VectorTile | undefined;
  const layers = decode(bytes, { names, take: (read) => (kept = read) });
  const keptBytes = names.reduce((sum, name) => sum + (layers.get(name)?.bytes ?? 0), 0);

  tileBytes.set(layers, bytes);
  if (kept) placingReads.set(layers, { read: kept, names, instance: vectorTilesModule.instance });
  cache.weigh(url, decodedBytes(layers) + bytes.byteLength + keptBytes);

  return layers;
};

/** A vector tile the reader refused (a field cut short, a property past its layer's keys…): a real error, which the
 * worker answers as such, marked so that the page reports the first one (`BasemapWorkers`) */
export class MalformedTile extends Error {}

/** A tile's bytes read, every layer of it (renderers of other subsets share the tile). A malformed tile fails
 * (`MalformedTile`); a trap of the module fails the tile too, the module made again for the next ones */
const read = async (url: string, bytes: Uint8Array): Promise<Map<string, TileLayer>> => {
  if (!(await loadVectorTilesModule())) throw new Error(`isard: ${url}: no vector tiles module to read it`);

  try {
    return weighed(url, bytes);
  } catch (error) {
    if (recoverFromTrap(error))
      throw new Error(`isard: the vector tiles module trapped reading ${url}`, { cause: error });

    throw new MalformedTile(`isard: the vector tile ${url} is malformed: ${String(error)}`, { cause: error });
  }
};

/** A tile's bytes, read from its file by the archives module (`pmtiles://`, `mbtiles://`), loaded with the first; else
 * downloaded by the vector tiles module: its timeouts and its retries (`isard-layers`' `xyz::download`). Undefined
 * where the source has none. `job`: the request asking for it, whose abort aborts the download when no other waits on
 * it */
const downloaded = async (url: string, priority: Priority, job?: number): Promise<Uint8Array | undefined> => {
  const controller = new AbortController();

  downloads.set(url, { controller, jobs: new Set([job]) });

  try {
    return isArchiveUrl(url)
      ? await archivedTileBytes(url, priority, controller.signal)
      : await moduleDownload(url, controller, (signal) => downloadTile(url, priority, signal));
  } finally {
    downloads.delete(url);
  }
};

/** Source tiles kept for the tiles made of them: a Mercator tile is made of 16 at most (`isard-layers`'
 * `vector_tiles::regrid`), its neighbours of mostly the same ones, so those of the last few tiles made */
const SOURCE_TILES_KEPT = 64;
/** The bytes of the source tiles of sources in another grid, by URL, as downloaded: the regrid module reads them, this
 * worker decodes only the tiles made of them */
const sourceTiles = new Lru<string, Promise<Uint8Array | undefined>>(SOURCE_TILES_KEPT);

/** The bytes of a source tile of a source in another grid, downloaded once for the tiles made of it; for no job of its
 * own (never aborted): the jobs of several tiles wait on it, through the tiles made */
const sourceTile = (url: string, priority: Priority): Promise<Uint8Array | undefined> => {
  const hit = sourceTiles.get(url);

  if (hit) return hit;

  const pending = downloaded(url, priority);

  pending.catch(() => sourceTiles.delete(url));
  sourceTiles.set(url, pending);

  return pending;
};

/** A vector tile, decoded (shared by every renderer of its URL); the first request's priority fetches it. `job`: the
 * request asking for it, whose abort aborts the download when no other waits on it */
export const tile = (
  url: string,
  priority: Priority = 'auto',
  job?: number,
): Promise<Map<string, TileLayer> | undefined> => {
  const hit = cache.get(url);

  if (hit) {
    downloads.get(url)?.jobs.add(job);

    return hit;
  }

  const pending = (async () => {
    // A tile of a source in another grid: made by the regrid module (`isard-layers`' `vector_tiles::regrid`) from that
    // source's tiles' bytes
    const bytes = isRegriddedTile(url)
      ? await regriddedTile(url, (sourceUrl) => sourceTile(sourceUrl, priority))
      : await downloaded(url, priority, job);

    return bytes && read(url, bytes);
  })();

  pending.catch(() => cache.delete(url));
  cache.set(url, pending);

  return pending;
};
