/**
 * The styles of the vector basemaps (`VectorTiles`): the known ones and their credits, a style loaded with its vector
 * source resolved (a TileJSON, a PMTiles archive) and its raster sources, the fonts of its labels, the style layers
 * of buildings.
 */

import { isStyle, labelFont, type RasterSource, type Style, type StyleLayer } from '../../style/vectorstyle.ts';
import { fetchOk } from '../../util/fetch.ts';
import { isRecord } from '../../util/guards.ts';
import { OPENFREEMAP_ATTRIBUTION } from '../basemaps.ts';
import { IGN_ATTRIBUTION } from '../geoplateforme.ts';
import { mbtiles, mbtilesUrl } from '../mbtiles.ts';
import { pmtiles, pmtilesUrl } from '../pmtiles.ts';

/** OpenFreeMap's styles: OpenStreetMap data in the OpenMapTiles schema, worldwide, free and without a key */
export const OPENFREEMAP_STYLES = {
  positron: 'https://tiles.openfreemap.org/styles/positron',
  liberty: 'https://tiles.openfreemap.org/styles/liberty',
  bright: 'https://tiles.openfreemap.org/styles/bright',
  dark: 'https://tiles.openfreemap.org/styles/dark',
  fiord: 'https://tiles.openfreemap.org/styles/fiord',
} as const;

/** PLAN.IGN vector styles of the Géoplateforme (France) */
export const PLAN_STYLES = {
  standard: 'https://data.geopf.fr/annexes/ressources/vectorTiles/styles/PLAN.IGN/standard.json',
  grey: 'https://data.geopf.fr/annexes/ressources/vectorTiles/styles/PLAN.IGN/gris.json',
} as const;

/** Vector basemaps by name (see `BasemapName`) */
export const VECTOR_BASEMAPS = {
  'osm-positron': OPENFREEMAP_STYLES.positron,
  'osm-liberty': OPENFREEMAP_STYLES.liberty,
  'osm-bright': OPENFREEMAP_STYLES.bright,
  'osm-dark': OPENFREEMAP_STYLES.dark,
  'ign-plan-vector': PLAN_STYLES.standard,
  'ign-plan-grey-vector': PLAN_STYLES.grey,
} as const;

/** The credits of a known style: OpenFreeMap's, PLAN.IGN's */
export const styleAttribution = (style: string | Style): string | undefined => {
  if (typeof style !== 'string') return undefined;
  if (Object.values(OPENFREEMAP_STYLES).some((s) => s === style)) return OPENFREEMAP_ATTRIBUTION;
  if (Object.values(PLAN_STYLES).some((s) => s === style)) return IGN_ATTRIBUTION;

  return undefined;
};

/** Deepest level of a vector source that does not give its own */
const DEFAULT_MAXZOOM = 14;

/** Deepest level of a raster source that does not give its own */
const DEFAULT_RASTER_MAXZOOM = 22;

/** Tile size of a raster source that does not give its own (pixels) */
const DEFAULT_RASTER_TILE_SIZE = 512;

/** A style loaded: its layers of its vector source (and of its raster sources), the source's tiles and deepest level */
export interface LoadedStyle {
  style: Style;
  tiles: string;
  maxzoom: number;
  rasters: Record<string, RasterSource>;
}

/** Fetches a JSON document (a style, a TileJSON) */
const json = async (url: string): Promise<unknown> => {
  const response = await fetchOk(url);

  return response.json();
};

/** A style fetched: a MapLibre style, or an error */
const fetchStyle = async (url: string): Promise<Style> => {
  const style = await json(url);

  if (!isStyle(style)) throw new Error(`isard: ${url}: not a MapLibre style`);

  return style;
};

/** What a basemap reads of a TileJSON */
interface TileJson {
  tiles: string[];
  maxzoom?: number;
}

const isTileJson = (value: unknown): value is TileJson =>
  isRecord(value) &&
  Array.isArray(value.tiles) &&
  value.tiles.every((t) => typeof t === 'string') &&
  (value.maxzoom === undefined || typeof value.maxzoom === 'number');

/** A TileJSON fetched, or an error */
const fetchTileJson = async (url: string): Promise<TileJson> => {
  const tilejson = await json(url);

  if (!isTileJson(tilejson)) throw new Error(`isard: ${url}: not a TileJSON`);

  return tilejson;
};

/**
 * A style source's tiles and deepest level: a `pmtiles://` archive (its `url`, or a `tiles` template) read for its
 * header, its tiles then named `pmtiles://<absolute archive URL>/{z}/{x}/{y}` for the workers; an `mbtiles://` file
 * likewise, its deepest level from its metadata; other sources as they are
 */
const resolveSource = async (source: Style['sources'][string]): Promise<{ tiles?: string[]; maxzoom?: number }> => {
  const given = source.url ?? source.tiles?.[0] ?? '';
  const file = mbtilesUrl(given.replace(/\/\{z\}\/\{x\}\/\{y\}$/, ''));

  if (file) {
    const deepest = Number((await mbtiles(file).metadata()).maxzoom);

    return {
      tiles: [`mbtiles://${file}/{z}/{x}/{y}`],
      maxzoom: source.maxzoom ?? (Number.isFinite(deepest) ? deepest : 14),
    };
  }

  const archive = pmtilesUrl(given.replace(/\/\{z\}\/\{x\}\/\{y\}$/, ''));

  if (!archive)
    return {
      ...(source.tiles ? { tiles: source.tiles } : {}),
      ...(source.maxzoom === undefined ? {} : { maxzoom: source.maxzoom }),
    };

  const header = await pmtiles(archive).header();

  return { tiles: [`pmtiles://${archive}/{z}/{x}/{y}`], maxzoom: source.maxzoom ?? header.maxZoom };
};

/** A style (its URL, or the style itself) loaded, with its first vector source resolved and its raster sources */
export const loadStyle = async (input: string | Style): Promise<LoadedStyle> => {
  const style = typeof input === 'string' ? await fetchStyle(input) : input;
  const [name, source] = Object.entries(style.sources).find(([, s]) => s.type === 'vector') ?? [];

  if (!name || !source) throw new Error('isard: the style has no vector source');

  const resolved = await resolveSource(source);
  const tilejson = !resolved.tiles && source.url ? await fetchTileJson(source.url) : undefined;
  const tiles = tilejson === undefined ? resolved.tiles : tilejson.tiles;
  const maxzoom = resolved.maxzoom ?? tilejson?.maxzoom;
  const template = tiles?.[0];

  if (!template) throw new Error(`isard: the source ${name} has no tiles`);

  // Its raster sources of tiles, drawn into the same images (the shaded relief of a style at low zoom)
  const rasters: Record<string, RasterSource> = {};

  for (const [key, s] of Object.entries(style.sources)) {
    if (s.type !== 'raster') continue;

    const r = await resolveSource(s);
    const url = r.tiles?.[0];

    if (url) {
      rasters[key] = {
        tiles: url,
        maxzoom: r.maxzoom ?? DEFAULT_RASTER_MAXZOOM,
        tileSize: s.tileSize ?? DEFAULT_RASTER_TILE_SIZE,
      };
    }
  }

  // Only the layers of those sources (and the background); other types (hillshade, heatmap…) are left out. The
  // application's style object stays as it is
  const layers = style.layers.filter(
    (l) =>
      l.type === 'background' ||
      (l.source === name && l.type !== 'raster') ||
      (l.type === 'raster' && l.source !== undefined && rasters[l.source] !== undefined),
  );

  return { style: { ...style, layers }, tiles: template, maxzoom: maxzoom ?? DEFAULT_MAXZOOM, rasters };
};

/** The fonts of the style's labels, for its glyphs (the first of each `text-font`, as the workers take it) */
export const styleFonts = (style: Style): string[] => {
  const fonts = new Set<string>();

  style.layers.forEach((layer) => {
    const font = layer.layout?.['text-font'];

    if (layer.type === 'symbol' && Array.isArray(font) && typeof font[0] === 'string') fonts.add(labelFont(font[0]));
  });

  return [...fonts];
};

/** The style layers of buildings, by default: PLAN IGN's `bati_surf` (not its built-up areas nor its parks), the
 * OpenMapTiles' `building` */
export const isBuildings = (layer: StyleLayer): boolean =>
  ['bati_surf', 'building'].includes(layer['source-layer'] ?? '');

/** Whether a style layer is a fill (or fill-extrusion) layer that `layers` keeps: the polygons extruded or flowed
 * round */
export const isPolygonLayer =
  (layers: (layer: StyleLayer) => boolean) =>
  (layer: StyleLayer): boolean =>
    (layer.type === 'fill' || layer.type === 'fill-extrusion') && layers(layer);
