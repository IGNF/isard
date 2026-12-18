/**
 * Files that hold tiles, read by the archives module (`isard_archives_bg.wasm`, `bindings/archives`: `isard-layers`'
 * `xyz::archive`, in the page or in a worker alike), loaded beside the vector tiles module with the first file: a
 * PMTiles archive (`pmtiles://<archive>`) or an MBTiles file (`mbtiles://<file>`), read in place by range requests. A
 * tile URL `pmtiles://<archive>/{z}/{x}/{y}` names a tile of it, as MapLibre's protocol does; a GeoPackage's tile
 * tables (`gpkg://<file>/<table>/{z}/{x}/{y}`) and a Cloud-Optimized GeoTIFF's tiles
 * (`cog://<file>/<level>/<column>/<row>`) are read by the same module. A COG's grid is read with its first tile, for
 * the engine to plan its tiles (`cogGrid`).
 */

import { vectorTilesModule } from '../decoding/basemap/module.ts';
import type { Priority } from '../decoding/basemap/protocol.ts';
import { type CrsLike, forwardMany, getCrs, inverseMany } from '../geodesy/geodesy.api.ts';
import { type Ramp, rampTexels } from '../util/color.ts';
import { request } from '../util/fetch.ts';
import { isRecord } from '../util/guards.ts';
import { requestRules, sendRules } from '../util/requests.ts';
import initArchives, {
  __wbg_reset_state,
  cogValueRange,
  describeArchive,
  describeCog,
  readArchiveTile,
  readCogTile,
  readCogValues,
  setRequestHeaders,
  setUrlCheck,
} from '../wasm/isard_archives.js';

/** Where the archives module takes the page's request rules, for its range requests */
const rulesTaker = { setRequestHeaders, setUrlCheck };
/** The archives module, loaded once, with the page's request rules */
let archives: Promise<void> | undefined;

/** The archives module loaded, beside the vector tiles module (the URL the page gave), once */
const loadArchives = (url: string): Promise<void> => {
  const beside = vectorTilesModule.url;

  if (!beside) return Promise.reject(new Error(`isard: ${url}: no archives module to read it`));

  archives ??= initArchives({ module_or_path: request(new URL('isard_archives_bg.wasm', beside).href) }).then(() =>
    sendRules(rulesTaker, requestRules()),
  );
  archives.catch(() => {
    archives = undefined;
  });

  return archives;
};

/** The page's request rules given to the archives module when they change, once it is loaded */
export const sendRulesToArchives = (): void => {
  void archives?.then(
    () => sendRules(rulesTaker, requestRules()),
    () => undefined,
  );
};

/** A call of the archives module, loaded first; after a trap (a bug of the module, not of the file: its memory in no
 * known state) its instance is made again with a fresh memory, as the vector tiles module's (`recoverFromTrap`) */
/** @internal */
export const withArchives = async <T>(url: string, call: () => Promise<T>): Promise<T> => {
  await loadArchives(url);
  try {
    return await call();
  } catch (error) {
    if (error instanceof WebAssembly.RuntimeError) {
      __wbg_reset_state();
      sendRules(rulesTaker, requestRules());
    }
    throw error;
  }
};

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

/** Whether a URL names a tile of a GeoPackage's tile table (in the table's own grid) */
export const isGeoPackageUrl = (url: string): boolean => url.startsWith('gpkg://');

/** A URL of a GeoTIFF (`.tif`, `.tiff`): read as a COG */
export const isCog = (url: string): boolean => /\.tiff?(?:[?#]|$)/i.test(url);

/** A URL made absolute against the page (the workers read the file too); as it is out of a browser */
export const absoluteUrl = (url: string): string => {
  const from = pageUrl();

  try {
    return from ? new URL(url, from).href : url;
  } catch {
    return url;
  }
};

/** How a COG's tile is read: its values (a relief's altitudes), or an image, its one sample colored by 256 colors
 * from `min` to `max` (none: grey) */
export type CogRead = 'values' | { rgba?: Uint8Array; min?: number; max?: number };

/** A COG's tile: an image of its pixels within the file's image, or its values there */
export type CogTile = ImageBitmap | { values: Float32Array<ArrayBuffer>; width: number; height: number };

/** The images as the engine copies them: their alpha straight, their colors as they are */
const AS_STORED: ImageBitmapOptions = { premultiplyAlpha: 'none', colorSpaceConversion: 'none' };

/** The tile of a COG at `url` (`cog://<file>/<level>/<column>/<row>`), read and decoded here (in a worker of the map,
 * or in the page without workers); undefined where the file has none */
export const cogTile = async (
  url: string,
  priority: Priority,
  signal: AbortSignal,
  read: CogRead,
): Promise<CogTile | undefined> => {
  if (read === 'values') return withArchives(url, () => readCogValues(url, priority, signal));

  const tile = await withArchives(url, () =>
    readCogTile(url, priority, signal, read.rgba, read.min ?? 0, read.max ?? 1),
  );

  if (!tile) return undefined;

  const { width, height } = tile;

  if ('pixels' in tile) {
    const { buffer, byteOffset, byteLength } = tile.pixels;

    return createImageBitmap(
      new ImageData(new Uint8ClampedArray(buffer, byteOffset, byteLength), width, height),
      AS_STORED,
    );
  }

  // A JPEG or WebP tile, decoded by the browser: its pixels within the file's image
  return createImageBitmap(new Blob([tile.bytes]), 0, 0, width, height, AS_STORED);
};

/** The colors of a COG of one sample without a ramp: grey between the least and greatest values of its coarsest level */
const greyOverValues = async (url: string) => {
  const range = await withArchives(url, () => cogValueRange(url));

  return (
    range &&
    rampTexels([
      [range[0], '#000000'],
      [range[1], '#ffffff'],
    ])
  );
};

/**
 * The grid of a COG as the engine takes it (`addRaster`'s `grid`, `setTerrain`'s `cogs`): read from the file's head
 * with its first tile (`open`, the file's URL absolute), its CRS's conversions the geodesy module's (`crs`, else the
 * CRS of the EPSG code its keys give), one sample colored by `ramp` (else grey; a relief reads its values: `false`)
 */
export const cogGrid = ({ crs, ramp }: { crs?: CrsLike | undefined; ramp?: Ramp | undefined | false }) => ({
  open: async (url: string) => {
    const cog = await withArchives(url, () => describeCog(url));
    const named = crs ?? (cog.epsg === undefined ? undefined : `EPSG:${cog.epsg}`);

    if (named === undefined) throw new Error(`isard: the CRS of ${url} is one of its own: give it (crs)`);

    const resolved = getCrs(named);
    const grey = ramp === undefined && cog.takesColors ? await greyOverValues(url) : undefined;
    const colors = ramp ? rampTexels(ramp) : grey;

    return {
      ids: cog.ids,
      numbers: cog.numbers,
      extent: cog.extent,
      ...(colors ? { colors } : {}),
      forward: (points: Float64Array) => forwardMany(resolved, points),
      inverse: (points: Float64Array) => inverseMany(resolved, points),
    };
  },
});

/** The bytes of the tile at `url` (`pmtiles://…/{z}/{x}/{y}`, `mbtiles://…` or `gpkg://…/<table>/{z}/{x}/{y}`),
 * decompressed, undefined where its file has none */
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
