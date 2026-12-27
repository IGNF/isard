/**
 * The styles of the vector basemaps (`VectorTiles`), the known ones and their credits apart (`styles.api.ts`, made
 * from `crates/domain/layers/data/vector-styles.json`): a style loaded by the engine
 * (`isard_layers::maplibre_style::load`: its vector source resolved, its TileJSON fetched, its raster sources) with the
 * archived sources it names read here (PMTiles, MBTiles).
 */

import { engineBindings } from '../../engine-loader.ts';
import { isStyle, type RasterSource, type Style, type StyleLayer } from '../../style/style.ts';
import type { LoadedVectorStyle } from '../../wasm/isard_webgpu.js';
import { archiveDescription, archiveUrl } from '../archives.ts';

/** A style loaded: its layers of its vector source (and of its raster sources), the source's tiles and deepest level */
export interface LoadedStyle {
  style: Style;
  tiles: string;
  maxzoom: number;
  rasters: Record<string, RasterSource>;
}

/** A style loaded, with the engine's own copy of it, which says what its layers and its labels draw and loads its
 * sprites; freed with its `VectorTiles` */
export interface EngineStyle extends LoadedStyle {
  engineStyle: LoadedVectorStyle;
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

/** What the engine's copy of a style says */
const readStyle = (engineStyle: LoadedVectorStyle): LoadedStyle => {
  const { style: text, tiles, maxzoom, rasters } = engineStyle.read();
  const style: unknown = JSON.parse(text);

  // The engine keeps the style's own shape: a failure here is the engine's
  if (!isStyle(style)) throw new Error('isard: the engine loaded a style that is not one');

  return {
    style,
    tiles,
    maxzoom,
    rasters: Object.fromEntries(rasters.map(({ name, ...raster }) => [name, raster])),
  };
};

/** A style (its URL, or the style itself) loaded by the engine, with its first vector source resolved and its raster
 * sources; its buildings drawn as flat fills when `flatBuildings`. The application's style object stays as it is */
export const loadVectorStyle = async (input: string | Style, flatBuildings: boolean): Promise<EngineStyle> => {
  const { loadVectorStyle: load } = await engineBindings();
  const engineStyle =
    typeof input === 'string'
      ? await load(input, undefined, archiveTiles, flatBuildings)
      : await load(undefined, JSON.stringify(input), archiveTiles, flatBuildings);

  try {
    return { ...readStyle(engineStyle), engineStyle };
  } catch (error) {
    engineStyle.free();
    throw error;
  }
};

/** Which of a style's `layers` `keep` keeps, as the engine takes them: 1 for a layer kept, 0 for one left out */
export const keptLayers = (layers: readonly StyleLayer[], keep: (layer: StyleLayer) => boolean): Uint8Array =>
  Uint8Array.from(layers, (layer) => (keep(layer) ? 1 : 0));
