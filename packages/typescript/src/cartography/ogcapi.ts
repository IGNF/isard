/**
 * The OGC APIs: features from OGC API - Features (by box and by a CQL2 filter, in another CRS, paged by their links)
 * for the feature layers; a style's source from an OGC API - Tiles tileset (its metadata read by the services module,
 * `ogcTiles`), a vector tileset in another tile matrix set redrawn as Web Mercator tiles by the workers
 * (`cartography/regrid.ts`) until slice 13 reprojects it.
 */

import type { FeatureCollection, Properties } from '../data/features.ts';
import { isComputedCrs } from '../geodesy/geodesy.api.ts';
import { ogcTiles } from '../services/services.api.ts';
import { fetchOk } from '../util/fetch.ts';
import { gridZooms, resolveGrid } from './grid.ts';
import { regridTiles } from './regrid.ts';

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

/** What `ogcSource` asks for: of a list of tilesets, the one in `tileMatrixSet` (its id, `'WorldCRS84Quad'`, or its
 * URI; default the one in Web Mercator, else the first) */
export interface OgcSourceOptions {
  tileMatrixSet?: string;
  /** A map tileset's tiles' side in pixels (default 256, OGC API - Tiles' WebMercatorQuad) */
  tileSize?: number;
  signal?: AbortSignal;
}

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
  { signal, tileSize = 256, tileMatrixSet }: OgcSourceOptions = {},
): Promise<OgcSource> => {
  const {
    url: template,
    minZoom: minzoom,
    maxZoom: maxzoom,
    dataType,
    attribution,
    grid,
  } = await ogcTiles(String(url), { ...(signal ? { signal } : {}), ...(tileMatrixSet ? { tileMatrixSet } : {}) });
  const credit = attribution ? { attribution } : {};

  if (grid && dataType !== 'vector') {
    throw new Error(`isard: ${String(url)}: a map tileset in another grid than Web Mercator is ogcMapTiles'`);
  }
  if (grid) {
    if (!isComputedCrs(grid.crs)) {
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
