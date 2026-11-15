/**
 * The OGC APIs: features from OGC API - Features (by box and by a CQL2 filter, in another CRS, paged by their links)
 * for the feature layers; tiles from OGC API - Tiles (a tileset's metadata: its URL template, its levels) for a raster
 * layer or a vector style's source. A map tileset in another tile matrix set (`WorldCRS84Quad`, a Lambert-93 grid…) is
 * reprojected by the map, its grid read from its `tiling-scheme` link; a vector tileset in another one redrawn as Web
 * Mercator tiles by the workers (`basemap/regrid.ts`).
 */

import { gridZooms, resolveGrid, type TileGrid } from '../basemap/grid.ts';
import { regridTiles } from '../basemap/regrid.ts';
import { parseTileMatrixSet } from '../basemap/tms.ts';
import type { FeatureCollection, Properties } from '../layers/features.ts';
import type { RasterOptions } from '../types.ts';
import { fetchOk } from '../util/fetch.ts';
import { isBuiltInCrs } from './crs.ts';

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

/** The JSON of a URL, requested with the page's rules */
const json = async (url: string | URL, signal: AbortSignal | undefined): Promise<unknown> =>
  (await fetchOk(url, { ...(signal ? { signal } : {}), headers: { Accept: 'application/json' } })).json();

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
 * its tiles are images (`'map'`) or vector tiles (`'vector'`), its credits; in another grid than Web Mercator, that
 * grid (its levels then the grid's matrices) */
export interface OgcTileset {
  url: string;
  minZoom: number;
  maxZoom: number;
  dataType: 'map' | 'vector';
  attribution?: string;
  grid?: TileGrid;
}

/** What `ogcTiles` asks for */
export interface OgcTilesOptions {
  /** Of a list of tilesets, the one in this tile matrix set (its id, `'WorldCRS84Quad'`, or its URI); default the
   * one in Web Mercator, else the first */
  tileMatrixSet?: string;
  signal?: AbortSignal;
}

/** The level numbers of a tileset's limits, if it has some */
const levelsOf = (tileset: Record<string, unknown>): number[] =>
  (Array.isArray(tileset.tileMatrixSetLimits) ? tileset.tileMatrixSetLimits : [])
    .map((limit) => (isRecord(limit) ? Number(limit.tileMatrix) : Number.NaN))
    .filter(Number.isInteger);

/** Whether a tileset's grid is the tile matrix set `id` (its id, or the end of its URI) */
const isIn =
  (id: string) =>
  (tileset: Record<string, unknown>): boolean =>
    [tileset.tileMatrixSetURI, tileset.tileMatrixSetId, tileset.tileMatrixSet].some(
      (t) => typeof t === 'string' && (t === id || t.toLowerCase().endsWith(`/${id.toLowerCase()}`)),
    );

const isWebMercator = isIn('WebMercatorQuad');

/** The link of an answer to its tile matrix set's definition */
const isTilingScheme = (l: Link) => l.rel?.endsWith('tiling-scheme') === true;

/**
 * A tileset of OGC API - Tiles read from its metadata (`…/tiles/WebMercatorQuad`, or the list of a collection's
 * tilesets `…/tiles`, the one in `tileMatrixSet` taken, else its Web Mercator one, else the first): its tiles' URL
 * template, its levels, its kind. In another grid than Web Mercator, its tile matrix set read from its `tiling-scheme`
 * link: the grid its tiles are reprojected from
 */
export const ogcTiles = async (url: string | URL, options: OgcTilesOptions = {}): Promise<OgcTileset> => {
  const { signal, tileMatrixSet } = options;
  const answer: unknown = await json(url, signal);

  if (!isRecord(answer)) throw new Error(`isard: ${String(url)}: not a tileset`);
  // A list of tilesets: the one asked for, else its Web Mercator one, else the first
  if (Array.isArray(answer.tilesets)) {
    const tilesets = answer.tilesets.filter(isRecord);
    const listed = tileMatrixSet ? tilesets.find(isIn(tileMatrixSet)) : (tilesets.find(isWebMercator) ?? tilesets[0]);
    // Its own link (`self`), else the first that is not its tiling scheme's
    const links = listed ? linksOf(listed) : [];
    const link = links.find((l) => l.rel === 'self') ?? links.find((l) => !isTilingScheme(l));

    if (!link) throw new Error(`isard: ${String(url)}: no tileset in ${tileMatrixSet ?? 'Web Mercator'}`);

    return ogcTiles(resolve(link.href, url), signal ? { signal } : {});
  }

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
  const grid = isWebMercator(answer) ? undefined : await gridOf(answer, url, signal);

  return {
    url: template,
    minZoom: levels.length > 0 ? Math.min(...levels) : 0,
    maxZoom: levels.length > 0 ? Math.max(...levels) : 22,
    dataType,
    ...(typeof answer.attribution === 'string' ? { attribution: answer.attribution } : {}),
    ...(grid ? { grid } : {}),
  };
};

/** The tile grid of a tileset in another grid than Web Mercator: its tile matrix set from its `tiling-scheme` link,
 * restricted to its limits */
const gridOf = async (
  tileset: Record<string, unknown>,
  url: string | URL,
  signal: AbortSignal | undefined,
): Promise<TileGrid> => {
  const scheme = linksOf(tileset).find(isTilingScheme);

  if (!scheme) throw new Error(`isard: ${String(url)}: not in Web Mercator, and no link to its tile matrix set`);

  return parseTileMatrixSet(await json(resolve(scheme.href, url), signal), tileset.tileMatrixSetLimits);
};

/** A raster layer's options from an OGC API - Tiles map tileset (`ogcTiles`): `map.addRaster(await ogcMapTiles(url))`;
 * in another grid than Web Mercator, with that grid (`grid`), reprojected by the map */
export const ogcMapTiles = async (
  url: string | URL,
  options: Omit<RasterOptions, 'url'> & OgcTilesOptions = {},
): Promise<RasterOptions> => {
  const { signal, tileMatrixSet, ...raster } = options;
  const tileset = await ogcTiles(url, { ...(signal ? { signal } : {}), ...(tileMatrixSet ? { tileMatrixSet } : {}) });

  if (tileset.dataType !== 'map') throw new Error(`isard: ${String(url)}: vector tiles, a style's source (ogcSource)`);

  return {
    url: tileset.url,
    // In another grid, the map's zooms those its matrices span
    ...(tileset.grid ? { grid: tileset.grid } : { minZoom: tileset.minZoom, maxZoom: tileset.maxZoom }),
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
 * `tileSize`: a map tileset's tiles' side in pixels (default 256, OGC API - Tiles' WebMercatorQuad). A vector tileset
 * in another tile matrix set (`tileMatrixSet`, a CRS built into isard: Lambert-93, UTM, the polar grids…) is redrawn as
 * Web Mercator tiles by the map's workers; a map tileset in another one is `ogcMapTiles`'
 */
export const ogcSource = async (
  url: string | URL,
  { signal, tileSize = 256, tileMatrixSet }: { tileSize?: number } & OgcTilesOptions = {},
): Promise<OgcSource> => {
  const {
    url: template,
    minZoom: minzoom,
    maxZoom: maxzoom,
    dataType,
    attribution,
    grid,
  } = await ogcTiles(url, { ...(signal ? { signal } : {}), ...(tileMatrixSet ? { tileMatrixSet } : {}) });
  const credit = attribution ? { attribution } : {};

  if (grid && dataType !== 'vector') {
    throw new Error(`isard: ${String(url)}: a map tileset in another grid than Web Mercator is ogcMapTiles'`);
  }
  if (grid) {
    if (typeof grid.crs !== 'string' || !isBuiltInCrs(grid.crs)) {
      throw new Error(`isard: ${String(url)}: vector tiles in another grid need a CRS built into isard`);
    }

    const zooms = gridZooms(resolveGrid(grid));

    return {
      type: 'vector',
      tiles: [regridTiles(template, grid)],
      minzoom: zooms.minZoom,
      maxzoom: zooms.maxZoom,
      ...credit,
    };
  }

  return dataType === 'vector'
    ? { type: 'vector', tiles: [template], minzoom, maxzoom, ...credit }
    : { type: 'raster', tiles: [template], tileSize, minzoom, maxzoom, ...credit };
};
