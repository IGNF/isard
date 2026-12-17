/**
 * The styles of the vector basemaps (`VectorTiles`), the known ones and their credits apart (`styles.api.ts`, made
 * from `crates/domain/layers/data/vector-styles.json`): a style loaded by the engine (`isard_layers::maplibre_style::load`:
 * its vector source resolved, its TileJSON fetched, its raster sources) with the archived sources it names read here (PMTiles, MBTiles).
 */

import { engineBindings } from '../../engine-loader.ts';
import { isStyle, type RasterSource, type Style } from '../../style/vectorstyle.ts';
import { archiveDescription, archiveUrl } from '../archives.ts';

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
 * header (by the archives module, `archives.ts`), its tiles then named `pmtiles://<absolute archive URL>/{z}/{x}/{y}`
 * for the workers; an `mbtiles://` file likewise, its deepest level from its metadata; undefined for a source not in
 * an archive. The rest of the style is loaded by the engine (`loadVectorStyle`)
 */
const archiveTiles = async (given: string): Promise<{ tiles: string; maxzoom?: number } | undefined> => {
  const file = archiveUrl(given.replace(/\/\{z\}\/\{x\}\/\{y\}$/, ''));

  if (!file) return undefined;

  const { maxZoom, metadata } = await archiveDescription(file);
  // An MBTiles file whose metadata does not say its deepest level
  const deepest = file.startsWith('mbtiles://') && metadata.maxzoom === undefined ? MBTILES_MAXZOOM : maxZoom;

  return { tiles: `${file}/{z}/{x}/{y}`, maxzoom: deepest };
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
