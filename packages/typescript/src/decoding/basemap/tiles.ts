/** The state a basemap worker shares among its jobs: the renderers (a style's layers over a source), the decoded vector
 * tiles and raster images it keeps, the requests in progress, and the style's values as its jobs read them */

import { tileBytes as archivedTileBytes, isArchiveUrl, isGeoPackageUrl } from '../../cartography/archives.ts';
import { isRegriddedTile, regriddedTile } from '../../cartography/regrid.ts';
import { decode, decodedBytes, type TileLayer } from '../../data/mvt.ts';
import {
  type Context,
  color,
  css,
  evaluate,
  isExpression,
  type RasterSource,
  type StyleLayer,
} from '../../style/vectorstyle.ts';
import { httpError } from '../../util/fetch.ts';
import { latitude, longitude, tileUrl } from '../../util/geo.ts';
import { isRecord } from '../../util/guards.ts';
import { Lru } from '../../util/lru.ts';
import { clamp } from '../../util/math.ts';
import { allowedUrl, ruleHeaders } from '../../util/requests.ts';
import type { VectorTile } from '../../wasm/isard_vector_tiles.js';
import { downloadTile } from '../../wasm/isard_vector_tiles.js';
import { loadVectorTilesModule, moduleDownload, recoverFromTrap, vectorTilesModule } from './module.ts';
import type { Priority } from './protocol.ts';

export interface Renderer {
  tiles: string;
  maxzoom: number;
  layers: StyleLayer[];
  rasters: Record<string, RasterSource>;
  sprites: Sprite[];
  /** The style's glyph URL (`{fontstack}`, `{range}`): the lengths of the texts along lines */
  glyphs?: string;
  /** Fill patterns by icon name, cut from the sprites once */
  patterns: Map<string, OffscreenCanvas | undefined>;
}

/** A sprite of the style: its id, its index as the server gave it (`{ name: { x, y, width, height, pixelRatio } }`) and
 * its sheet */
export interface Sprite {
  id: string;
  index: Record<string, unknown>;
  image: ImageBitmap;
}

/** An image of a sprite's index: its rectangle in the sheet (pixels) and its pixels per CSS pixel */
interface SheetImage {
  x: number;
  y: number;
  width: number;
  height: number;
  pixelRatio?: number;
}

const isSheetImage = (value: unknown): value is SheetImage =>
  isRecord(value) &&
  [value.x, value.y, value.width, value.height].every((v) => typeof v === 'number') &&
  (value.pixelRatio === undefined || typeof value.pixelRatio === 'number');

/** The name an image has in the index of sprite `id`, from its name in the style: its own in the `default` sprite,
 * what follows `id:` in another; undefined for an image of another sprite */
const nameInSprite = (id: string, name: string): string | undefined => {
  if (id === 'default') return name;

  return name.startsWith(`${id}:`) ? name.slice(id.length + 1) : undefined;
};

/** An image of the sprites, by its name in the style, and its sheet */
export const spriteIcon = (r: Renderer, name: string): { icon: SheetImage; image: ImageBitmap } | undefined => {
  for (const sprite of r.sprites) {
    const own = nameInSprite(sprite.id, name);
    const icon = own === undefined ? undefined : sprite.index[own];

    if (isSheetImage(icon)) return { icon, image: sprite.image };
  }

  return undefined;
};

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
/** Longest wait for an image's server to answer (ms): past it the connection is taken as hung, the request fails and
 * the image is asked again, rather than every view of it waiting on it (the vector tiles': `isard-layers`'s
 * `xyz::download`) */
const ANSWER_TIMEOUT_MS = 10_000;
/** Longest an image's body may take once its server answered (ms): a slow link (a mobile network) brings it slowly,
 * not never; given up before it, it would be asked again and again */
const BODY_TIMEOUT_MS = 120_000;

/** An image's request, its response used by `use`: given up when its server has not answered after
 * `ANSWER_TIMEOUT_MS` or its body is not in after `BODY_TIMEOUT_MS`. Here until the `ImageDecode` port, whose
 * browser side can hand the response itself to `createImageBitmap`: through the vector tiles module, a request cost
 * 11 to 13 µs more */
const timed = async <T>(url: string, priority: Priority, use: (response: Response) => Promise<T>): Promise<T> => {
  // Refused (`setAllowedOrigins`, reported): no image there, never asked again
  if (!allowedUrl(url)) return use(new Response(null, { status: 204 }));

  const controller = new AbortController();
  const giveUp = (reason: string) => () => controller.abort(new DOMException(reason, 'TimeoutError'));
  const answer = setTimeout(giveUp(`${url}: no answer`), ANSWER_TIMEOUT_MS);
  const body = setTimeout(giveUp(`${url}: too slow`), BODY_TIMEOUT_MS);

  try {
    const init: PriorityInit = { priority, signal: controller.signal };
    // Checked above: the rules' headers only
    const response = await fetch(url, ruleHeaders(url, init));

    clearTimeout(answer);

    return await use(response);
  } finally {
    clearTimeout(answer);
    clearTimeout(body);
  }
};

/** `RequestInit` with the fetch priority, which the TypeScript DOM library may not know yet */
type PriorityInit = RequestInit & { priority?: Priority };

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

/** Images of the raster sources by URL. An image dropped is freed once settled, after the renders that awaited it have
 * drawn it (they draw without awaiting again) */
const images = new Lru<string, Promise<ImageBitmap | undefined>>(64, (evicted) =>
  evicted.then(
    (bitmap) => setTimeout(() => bitmap?.close(), 0),
    () => undefined,
  ),
);

/** An image of a raster source (shared by every renderer); undefined where the source has none */
export const image = (url: string, priority: Priority = 'auto'): Promise<ImageBitmap | undefined> => {
  const hit = images.get(url);

  if (hit) return hit;

  const pending = (async () => {
    // A tile of a file that holds them (`pmtiles://…/{z}/{x}/{y}`, `mbtiles://…` by the module, `gpkg://…`)
    const archived = isArchiveUrl(url) || isGeoPackageUrl(url) ? archivedTileBytes(url, priority) : false;

    if (archived) {
      const bytes = await archived;

      return bytes && createImageBitmap(new Blob([bytes]));
    }

    return timed(url, priority, async (response) => {
      if (response.status === 404 || response.status === 204) return undefined;
      if (!response.ok) throw httpError(url, response.status);

      return createImageBitmap(await response.blob());
    });
  })();

  pending.catch(() => images.delete(url));
  images.set(url, pending);

  return pending;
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

/** The vector tile to draw a raster tile from, and where the raster tile lies in it (tile units) */
export const source = (r: Renderer, z: number, x: number, y: number) => {
  const vz = clamp(z - 1, 0, r.maxzoom);
  const d = z - vz;
  const n = 2 ** Math.max(0, d);
  const [vx, vy] = d >= 0 ? [Math.floor(x / n), Math.floor(y / n)] : [x, y];
  const url = tileUrl(r.tiles, vz, vx, vy);
  // Fraction of the vector tile covered, and the offset in it
  const part = 1 / n;

  return { url, vz, vx, vy, part, ox: (x % n) * part, oy: (y % n) * part };
};

export const value = (layer: StyleLayer, group: 'paint' | 'layout', key: string, ctx: Context, fallback: unknown) => {
  const v = layer[group]?.[key];

  if (v === undefined) return fallback;

  // An array that is not an expression is a literal value (`text-font`, `text-offset`, `line-dasharray`)
  const out = Array.isArray(v) && !isExpression(v) ? v : evaluate(v, ctx);

  return out === undefined || out === null ? fallback : out;
};

/** A color with an opacity, for the canvas */
export const paint = (c: unknown, opacity: number): string => {
  const rgba = color(c) ?? [0, 0, 0, 1];

  return css([rgba[0], rgba[1], rgba[2], rgba[3] * opacity]);
};

export const shown = (layer: StyleLayer, zoom: number): boolean => {
  if (layer.layout?.visibility === 'none') return false;

  return zoom >= (layer.minzoom ?? 0) && zoom < (layer.maxzoom ?? 24);
};

/** Longitude and latitude of a point of tile (z, x, y) in tile units */
export const lonLat = (z: number, x: number, y: number, extent: number, px: number, py: number): [number, number] => {
  const n = 2 ** z;

  return [longitude((x + px / extent) / n), latitude((y + py / extent) / n)];
};
