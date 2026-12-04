/**
 * The styles of the vector basemaps (`VectorTiles`): the known ones and their credits, a style loaded by the engine
 * (`isard_layers::maplibre_style::load`: its vector source resolved, its TileJSON fetched, its raster sources) with
 * the archived sources it names read here (PMTiles, MBTiles), the fonts of its labels, the style layers of buildings.
 */

import { engineBindings } from '../../engine-loader.ts';
import { isStyle, labelFont, type RasterSource, type Style, type StyleLayer } from '../../style/vectorstyle.ts';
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

/** A style loaded: its layers of its vector source (and of its raster sources), the source's tiles and deepest level */
export interface LoadedStyle {
  style: Style;
  tiles: string;
  maxzoom: number;
  rasters: Record<string, RasterSource>;
}

/** The deepest level of an `mbtiles://` file whose metadata does not say */
const MBTILES_MAXZOOM = 14;

/**
 * An archived source's tiles and deepest level: a `pmtiles://` archive (its `url`, or a `tiles` template) read for its
 * header, its tiles then named `pmtiles://<absolute archive URL>/{z}/{x}/{y}` for the workers; an `mbtiles://` file
 * likewise, its deepest level from its metadata; undefined for a source not in an archive. Read here until the
 * archives' slice; the rest of the style is loaded by the engine (`loadVectorStyle`)
 */
const archiveTiles = async (given: string): Promise<{ tiles: string; maxzoom?: number } | undefined> => {
  const location = given.replace(/\/\{z\}\/\{x\}\/\{y\}$/, '');
  const file = mbtilesUrl(location);

  if (file) {
    const deepest = Number((await mbtiles(file).metadata()).maxzoom);

    return { tiles: `mbtiles://${file}/{z}/{x}/{y}`, maxzoom: Number.isFinite(deepest) ? deepest : MBTILES_MAXZOOM };
  }

  const archive = pmtilesUrl(location);

  if (!archive) return undefined;

  const header = await pmtiles(archive).header();

  return { tiles: `pmtiles://${archive}/{z}/{x}/{y}`, maxzoom: header.maxZoom };
};

/** A style (its URL, or the style itself) loaded by the engine, with its first vector source resolved and its raster
 * sources. The application's style object stays as it is */
export const loadVectorStyle = async (input: string | Style): Promise<LoadedStyle> => {
  const { loadVectorStyle: load } = await engineBindings();
  const loaded =
    typeof input === 'string'
      ? await load(input, undefined, archiveTiles)
      : await load(undefined, JSON.stringify(input), archiveTiles);
  const style: unknown = JSON.parse(loaded.style);

  // The engine keeps the style's own shape: a failure here is the engine's
  if (!isStyle(style)) throw new Error('isard: the engine loaded a style that is not one');

  return {
    style,
    tiles: loaded.tiles,
    maxzoom: loaded.maxzoom,
    rasters: Object.fromEntries(loaded.rasters.map(({ name, ...raster }) => [name, raster])),
  };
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
