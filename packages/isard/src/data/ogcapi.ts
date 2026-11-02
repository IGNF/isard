/**
 * The OGC APIs: features from OGC API - Features (by box and by a CQL2 filter, in another CRS, paged by their links)
 * for the feature layers; tiles from OGC API - Tiles (a tileset's metadata: its URL template, its levels) for a raster
 * layer or a vector style's source. The tilesets in Web Mercator (`WebMercatorQuad`), the engine's grid.
 */

import type { FeatureCollection, Properties } from '../layers/features.ts';
import type { RasterOptions } from '../types.ts';
import { fetchOk } from '../util/fetch.ts';
import { withHeaders } from '../util/requests.ts';

/** What `ogcFeatures` asks for */
export interface OgcFeaturesOptions {
  /** The box the features meet: west, south, east, north (degrees) */
  bbox?: [west: number, south: number, east: number, north: number];
  /** A CQL2 filter (Part 3), as text by default: `"hauteur > 30"`, `"S_INTERSECTS(geometry, POINT(2.33 48.87))"` */
  filter?: string;
  /** The filter's language (default `'cql2-text'`) */
  filterLang?: 'cql2-text' | 'cql2-json';
  /** The CRS of the features' coordinates (Part 2), a URI (`'http://www.opengis.net/def/crs/EPSG/0/2154'`): the
   * collection names it in its `crs` member, the feature layers reproject it. Default the server's, CRS84 */
  crs?: string;
  /** The properties kept (default all of them) */
  properties?: string[];
  /** At most this many features (default 10 000) */
  count?: number;
  /** Features a page (default 1000), the next pages followed by their `next` link */
  pageSize?: number;
  signal?: AbortSignal;
}

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null;

/** A link of an OGC API answer */
interface Link {
  href: string;
  rel?: string;
  type?: string;
  templated?: boolean;
}

const isLink = (value: unknown): value is Link => isRecord(value) && typeof value.href === 'string';

/** The links of an answer */
const linksOf = (value: unknown): Link[] =>
  isRecord(value) && Array.isArray(value.links) ? value.links.filter(isLink) : [];

/** A page of features: a GeoJSON collection with its links */
type FeaturesPage<P> = FeatureCollection<P> & { links?: unknown[] };

const isFeaturesPage = <P>(value: unknown): value is FeaturesPage<P> =>
  isRecord(value) && Array.isArray(value.features);

/** The JSON of a URL, the page's request headers on it */
const json = async (url: string | URL, signal: AbortSignal | undefined): Promise<unknown> =>
  (
    await fetchOk(url, withHeaders(url, { ...(signal ? { signal } : {}), headers: { Accept: 'application/json' } }))
  ).json();

/** A link's URL, relative to the answer it came in */
const resolve = (href: string, base: string | URL): URL => new URL(href, base);

/**
 * Features of a collection of an OGC API - Features service as GeoJSON: `await ogcFeatures(url, 'buildings', { bbox,
 * filter: 'height > 30' })`, `url` the service's landing page. The pages followed by their `next` links until `count`
 * features or the last page. With `crs`, the coordinates come in it, the collection naming it (`crs` member)
 */
export const ogcFeatures = async <P = Properties>(
  url: string | URL,
  collection: string,
  options: OgcFeaturesOptions = {},
): Promise<FeatureCollection<P>> => {
  const { bbox, filter, filterLang = 'cql2-text', crs, properties, count = 10_000, pageSize = 1000, signal } = options;
  const items = new URL(`collections/${encodeURIComponent(collection)}/items`, `${String(url).replace(/\/?$/, '/')}`);

  // Spaces as %20, not + (URLSearchParams): a server re-encodes a + in its next link (%2B), which breaks the filter
  // past one page
  items.search = Object.entries({
    f: 'json',
    limit: String(Math.max(1, Math.min(pageSize, count))),
    ...(bbox ? { bbox: bbox.join(',') } : {}),
    ...(filter ? { filter, 'filter-lang': filterLang } : {}),
    ...(crs ? { crs } : {}),
    ...(properties ? { properties: properties.join(',') } : {}),
  })
    .map(([key, value]) => `${key}=${encodeURIComponent(value)}`)
    .join('&');

  const features: FeatureCollection<P>['features'] = [];
  let next: URL | undefined = items;

  while (next && features.length < count) {
    const page: unknown = await json(next, signal);

    if (!isFeaturesPage<P>(page)) throw new Error(`isard: ${String(next)}: not a GeoJSON feature collection`);
    features.push(...page.features);

    const link = linksOf(page).find((l) => l.rel === 'next');
    // An empty page ends it whatever its links say (a server that always links further)
    next = link && page.features.length > 0 ? resolve(link.href, next) : undefined;
  }

  return {
    type: 'FeatureCollection',
    features: features.slice(0, count),
    ...(crs ? { crs: { type: 'name', properties: { name: crs } } } : {}),
  };
};

/** A tileset of OGC API - Tiles as isard reads it: its tiles' URL template (`{z}`, `{x}`, `{y}`), its levels, whether
 * its tiles are images (`'map'`) or vector tiles (`'vector'`), its credits */
export interface OgcTileset {
  url: string;
  minZoom: number;
  maxZoom: number;
  dataType: 'map' | 'vector';
  attribution?: string;
}

/** The level numbers of a tileset's limits, if it has some */
const levelsOf = (tileset: Record<string, unknown>): number[] =>
  (Array.isArray(tileset.tileMatrixSetLimits) ? tileset.tileMatrixSetLimits : [])
    .map((limit) => (isRecord(limit) ? Number(limit.tileMatrix) : Number.NaN))
    .filter(Number.isInteger);

/** Whether a tileset's grid is Web Mercator's */
const isWebMercator = (tileset: Record<string, unknown>): boolean =>
  [tileset.tileMatrixSetURI, tileset.tileMatrixSetId, tileset.tileMatrixSet].some(
    (id) => typeof id === 'string' && /WebMercatorQuad$/i.test(id),
  );

/**
 * A tileset of OGC API - Tiles read from its metadata (`…/tiles/WebMercatorQuad`, or the list of a collection's
 * tilesets `…/tiles`, its Web Mercator one taken): its tiles' URL template, its levels, its kind. In Web Mercator only
 * (`WebMercatorQuad`, the engine's grid)
 */
export const ogcTiles = async (url: string | URL, { signal }: { signal?: AbortSignal } = {}): Promise<OgcTileset> => {
  const answer: unknown = await json(url, signal);

  if (!isRecord(answer)) throw new Error(`isard: ${String(url)}: not a tileset`);
  // A list of tilesets: its Web Mercator one
  if (Array.isArray(answer.tilesets)) {
    const listed = answer.tilesets.filter(isRecord).find(isWebMercator);
    // Its own link (`self`), else the first that is not its tiling scheme's
    const links = listed ? linksOf(listed) : [];
    const link = links.find((l) => l.rel === 'self') ?? links.find((l) => !l.rel?.endsWith('tiling-scheme'));

    if (!link) throw new Error(`isard: ${String(url)}: no tileset in Web Mercator (WebMercatorQuad)`);

    return ogcTiles(resolve(link.href, url), signal ? { signal } : {});
  }
  if (!isWebMercator(answer))
    throw new Error(`isard: ${String(url)}: a tileset in Web Mercator (WebMercatorQuad) only`);

  const tiles = linksOf(answer).filter((l) => l.rel === 'item' && l.href.includes('{tileMatrix}'));
  const vector = tiles.find((l) => /mapbox-vector-tile|mvt|pbf/i.test(l.type ?? ''));
  const image = tiles.find((l) => /^image\//.test(l.type ?? ''));
  const dataType = answer.dataType === 'vector' || (vector && !image) ? 'vector' : 'map';
  const link = (dataType === 'vector' ? vector : image) ?? tiles[0];

  if (!link) throw new Error(`isard: ${String(url)}: no URL template of its tiles`);

  const template = resolve(link.href.replace(/\{(tileMatrix|tileRow|tileCol)\}/g, '_$1_'), url)
    .toString()
    .replace('_tileMatrix_', '{z}')
    .replace('_tileRow_', '{y}')
    .replace('_tileCol_', '{x}');
  const levels = levelsOf(answer);

  return {
    url: template,
    minZoom: levels.length > 0 ? Math.min(...levels) : 0,
    maxZoom: levels.length > 0 ? Math.max(...levels) : 22,
    dataType,
    ...(typeof answer.attribution === 'string' ? { attribution: answer.attribution } : {}),
  };
};

/** A raster layer's options from an OGC API - Tiles map tileset (`ogcTiles`): `map.addRaster(await ogcMapTiles(url))` */
export const ogcMapTiles = async (
  url: string | URL,
  options: Omit<RasterOptions, 'url'> & { signal?: AbortSignal } = {},
): Promise<RasterOptions> => {
  const { signal, ...raster } = options;
  const tileset = await ogcTiles(url, signal ? { signal } : {});

  if (tileset.dataType !== 'map') throw new Error(`isard: ${String(url)}: vector tiles, a style's source (ogcSource)`);

  return {
    url: tileset.url,
    minZoom: tileset.minZoom,
    maxZoom: tileset.maxZoom,
    ...(tileset.attribution ? { attribution: tileset.attribution } : {}),
    ...raster,
  };
};

/** A style's source of a tileset (`ogcSource`): vector tiles, or images */
export type OgcSource =
  | { type: 'vector'; tiles: string[]; minzoom: number; maxzoom: number; attribution?: string }
  | { type: 'raster'; tiles: string[]; tileSize: number; minzoom: number; maxzoom: number; attribution?: string };

/**
 * A MapLibre style's source from an OGC API - Tiles tileset (`ogcTiles`), of the kind its metadata says: a vector
 * tileset a `{ type: 'vector', … }` source, a map tileset a `{ type: 'raster', tileSize, … }` one, drawn under the
 * vector layers into the same images (`tiles.raster()`). In a style's `sources`, given to `map.vectorTiles({ style })`.
 * `tileSize`: a map tileset's tiles' side in pixels (default 256, OGC API - Tiles' WebMercatorQuad)
 */
export const ogcSource = async (
  url: string | URL,
  { signal, tileSize = 256 }: { signal?: AbortSignal; tileSize?: number } = {},
): Promise<OgcSource> => {
  const {
    url: template,
    minZoom: minzoom,
    maxZoom: maxzoom,
    dataType,
    attribution,
  } = await ogcTiles(url, signal ? { signal } : {});
  const credit = attribution ? { attribution } : {};

  return dataType === 'vector'
    ? { type: 'vector', tiles: [template], minzoom, maxzoom, ...credit }
    : { type: 'raster', tiles: [template], tileSize, minzoom, maxzoom, ...credit };
};
