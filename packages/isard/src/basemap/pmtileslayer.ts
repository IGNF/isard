/** PMTiles archives on the map (`GeoMap.addPmtiles`): their images as a raster layer, or their vector tiles drawn with
 * the style given or a plain one made from their layers' names */

import type { RasterLayer } from '../layers/raster.ts';
import type { GeoMap } from '../map.ts';
import type { Placement, RasterOptions } from '../types.ts';
import { isRecord } from '../util/guards.ts';
import { mbtiles, mbtilesUrl } from './mbtiles.ts';
import { pmtiles, pmtilesUrl } from './pmtiles.ts';
import type { Style, StyleLayer } from './vectorstyle.ts';
import type { VectorTiles } from './vectortiles.ts';

/** Colors of the layers of `basicStyle`, in turn */
const BASIC_COLORS = ['#2f6fd1', '#d1495b', '#2a9d8f', '#e9a03b', '#7b5ea7', '#5c7a29', '#c8553d', '#3d8eb9'];

/**
 * A plain style for vector tiles known only by their layers' names (a PMTiles archive's `vector_layers`, an MBTiles'
 * metadata): each layer's polygons filled, its lines and outlines stroked and its points as circles, a color per
 * layer, the `name` of points as labels. `source` is the style's vector source (`url`: TileJSON or `pmtiles://…`, or
 * `tiles`)
 */
export const basicStyle = (
  source: { url?: string; tiles?: string[]; minzoom?: number; maxzoom?: number },
  layers: readonly string[],
): Style => {
  const out: StyleLayer[] = [];

  layers.forEach((name, i) => {
    const color = BASIC_COLORS[i % BASIC_COLORS.length] ?? '#2f6fd1';
    const base = { source: 'data', 'source-layer': name };

    out.push(
      { id: `${name}-fill`, type: 'fill', ...base, paint: { 'fill-color': color, 'fill-opacity': 0.18 } },
      { id: `${name}-line`, type: 'line', ...base, paint: { 'line-color': color, 'line-width': 1.2 } },
      {
        id: `${name}-circle`,
        type: 'circle',
        ...base,
        paint: { 'circle-color': color, 'circle-radius': 3.5, 'circle-stroke-color': '#fff', 'circle-stroke-width': 1 },
      },
    );
  });
  layers.forEach((name) => {
    out.push({
      id: `${name}-label`,
      type: 'symbol',
      source: 'data',
      'source-layer': name,
      filter: ['all', ['==', ['geometry-type'], 'Point'], ['has', 'name']],
      layout: { 'text-field': ['get', 'name'], 'text-size': 12, 'text-offset': [0, 0.9], 'text-anchor': 'top' },
      paint: { 'text-color': '#1d2433', 'text-halo-color': '#fff', 'text-halo-width': 1.5 },
    });
  });

  return { version: 8, sources: { data: { type: 'vector', ...source } }, layers: out };
};

/** Options of `GeoMap.addPmtiles` */
export interface PmtilesOptions extends Placement {
  /** The archive's URL (`pmtiles://` or not) */
  url: string;
  /** What the archive holds (default from its header: raster images or vector tiles) */
  kind?: 'raster' | 'vector';
  /** A MapLibre style for vector tiles (its vector source `pmtiles://…`); default `basicStyle` of the archive's layers */
  style?: Style;
  opacity?: number;
  /** Texture size of raster tiles (default 256; 512 for the sharper tiles of a 512 px archive) */
  size?: number;
  /** Credits, HTML (default the archive's `attribution` metadata, as text) */
  attribution?: string;
}

/** HTML of a file reduced to its text, escaped: credits from an archive's metadata cannot run in the page */
export const plainText = (html: string): string => {
  return html
    .replace(/<[^>]*>/g, '')
    .replace(/&(?!(amp|lt|gt|quot|copy|#\d+);)/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
};

/** @internal `GeoMap.addPmtiles`: a raster layer of the archive's images, or vector tiles with their raster layer and
 * labels */
export const pmtilesLayer = async (map: GeoMap, options: PmtilesOptions): Promise<RasterLayer | VectorTiles> => {
  const { url } = options;
  const archiveUrl = pmtilesUrl(url.startsWith('pmtiles://') ? url : `pmtiles://${url}`) ?? url;
  const archive = pmtiles(archiveUrl);
  const [header, metadata] = await Promise.all([
    archive.header(),
    archive.metadata().catch((): Record<string, unknown> => ({})),
  ]);
  const credit = metadata.attribution;
  const attribution = options.attribution ?? (typeof credit === 'string' && credit ? plainText(credit) : undefined);
  const kind = options.kind ?? (header.tileType === 'mvt' ? 'vector' : 'raster');
  const credits = attribution ? { attribution } : {};

  if (kind === 'raster') {
    return map.addRaster({
      url: `pmtiles://${archiveUrl}`,
      minZoom: header.minZoom,
      maxZoom: Math.max(header.maxZoom, 19),
      ...(options.opacity === undefined ? {} : { opacity: options.opacity }),
      ...(options.size === undefined ? {} : { size: options.size }),
      ...(options.before ? { before: options.before } : {}),
      ...credits,
    });
  }

  const layers = metadata.vector_layers;
  const names = Array.isArray(layers)
    ? layers.map((l) => (isRecord(l) ? l.id : undefined)).filter((id) => typeof id === 'string')
    : [];
  const style = options.style ?? basicStyle({ url: `pmtiles://${archiveUrl}` }, names);
  const tiles = map.vectorTiles({ style, ...credits });

  tiles.raster({
    ...(options.opacity === undefined ? {} : { opacity: options.opacity }),
    ...(options.before ? { before: options.before } : {}),
  });
  tiles.labels();

  return tiles;
};

/** A raster loader reading the tiles of a `pmtiles://` archive URL or an `mbtiles://` file URL (images of any size,
 * drawn at `size`); undefined for another URL */
export const pmtilesRasterLoader = (url: string, size: number): RasterOptions['loader'] => {
  const archiveUrl = pmtilesUrl(url);
  const fileUrl = mbtilesUrl(url);
  const archive = (archiveUrl && pmtiles(archiveUrl)) || (fileUrl && mbtiles(fileUrl));

  if (!archive) return undefined;

  return async (z, x, y, signal) => {
    const bytes = await archive.tile(z, x, y, signal);

    if (!bytes) return null;

    return createImageBitmap(new Blob([bytes]), { resizeWidth: size, resizeHeight: size });
  };
};

/** Options of `GeoMap.addMbtiles` */
export interface MbtilesOptions extends Placement {
  /** The file's URL (`mbtiles://` or not; a `blob:` URL of a file dropped on the page) */
  url: string;
  /** What the file holds (default from its `format` metadata: `pbf` vector tiles, else images) */
  kind?: 'raster' | 'vector';
  /** A MapLibre style for vector tiles (its vector source `mbtiles://…`); default `basicStyle` of the file's layers */
  style?: Style;
  opacity?: number;
  /** Texture size of raster tiles (default 256; 512 for the sharper tiles of a 512 px file) */
  size?: number;
  /** Credits, HTML (default the file's `attribution` metadata, as text) */
  attribution?: string;
}

/** The names of the vector layers of an MBTiles file's `json` metadata (`vector_layers`) */
const vectorLayersOf = (json: string | undefined): string[] => {
  try {
    const parsed: unknown = json ? JSON.parse(json) : undefined;
    const layers = isRecord(parsed) ? parsed.vector_layers : undefined;

    return Array.isArray(layers)
      ? layers.map((l) => (isRecord(l) ? l.id : undefined)).filter((id) => typeof id === 'string')
      : [];
  } catch {
    return [];
  }
};

/** @internal `GeoMap.addMbtiles`: a raster layer of the file's images, or vector tiles with their raster layer and
 * labels */
export const mbtilesLayer = async (map: GeoMap, options: MbtilesOptions): Promise<RasterLayer | VectorTiles> => {
  const { url } = options;
  const fileUrl = mbtilesUrl(url.startsWith('mbtiles://') ? url : `mbtiles://${url}`) ?? url;
  const metadata = await mbtiles(fileUrl).metadata();
  const credit = metadata.attribution;
  const attribution = options.attribution ?? (credit ? plainText(credit) : undefined);
  const kind = options.kind ?? (metadata.format === 'pbf' ? 'vector' : 'raster');
  const credits = attribution ? { attribution } : {};
  const zoom = (value: string | undefined, fallback: number) => {
    const n = Number(value);

    return value !== undefined && Number.isFinite(n) ? n : fallback;
  };

  if (kind === 'raster') {
    return map.addRaster({
      url: `mbtiles://${fileUrl}`,
      minZoom: zoom(metadata.minzoom, 0),
      maxZoom: Math.max(zoom(metadata.maxzoom, 19), 19),
      ...(options.opacity === undefined ? {} : { opacity: options.opacity }),
      ...(options.size === undefined ? {} : { size: options.size }),
      ...(options.before ? { before: options.before } : {}),
      ...credits,
    });
  }

  const style = options.style ?? basicStyle({ url: `mbtiles://${fileUrl}` }, vectorLayersOf(metadata.json));
  const tiles = map.vectorTiles({ style, ...credits });

  tiles.raster({
    ...(options.opacity === undefined ? {} : { opacity: options.opacity }),
    ...(options.before ? { before: options.before } : {}),
  });
  tiles.labels();

  return tiles;
};
