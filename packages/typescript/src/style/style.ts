/**
 * A MapLibre style as the application gives it: its JSON's types, public; and a raster source of it as the engine gives
 * it back, resolved (`RasterSource`). What it says is read and evaluated in Rust
 * (`isard_layers::maplibre_style`).
 */

import { isRecord } from '../util/guards.ts';

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

export interface StyleLayer {
  id: string;
  type: string;
  source?: string;
  'source-layer'?: string;
  minzoom?: number;
  maxzoom?: number;
  filter?: Json;
  layout?: Record<string, Json>;
  paint?: Record<string, Json>;
}

export interface Style {
  version: number;
  sources: Record<
    string,
    { type: string; tiles?: string[]; url?: string; maxzoom?: number; minzoom?: number; tileSize?: number }
  >;
  layers: StyleLayer[];
  glyphs?: string;
  /** One sprite's URL (without extension), or several with their ids (`id:name` names their images) */
  sprite?: string | { id: string; url: string }[];
}

/** A MapLibre style, as far as the basemap reads it: its sources and its layers (an id and a type each) */
export const isStyle = (value: unknown): value is Style =>
  isRecord(value) &&
  isRecord(value.sources) &&
  Object.values(value.sources).every((s) => isRecord(s) && typeof s.type === 'string') &&
  Array.isArray(value.layers) &&
  value.layers.every((l) => isRecord(l) && typeof l.id === 'string' && typeof l.type === 'string');

/** A raster source of a style: its tile URL, its deepest level and the CSS pixels of its tiles (MapLibre's
 * `tileSize`: 512 by default) */
export interface RasterSource {
  tiles: string;
  maxzoom: number;
  tileSize: number;
}

/** Which of a style's `layers` `keep` keeps, as the engine takes them: 1 for a layer kept, 0 for one left out */
export const keptLayers = (layers: readonly StyleLayer[], keep: (layer: StyleLayer) => boolean): Uint8Array =>
  Uint8Array.from(layers, (layer) => (keep(layer) ? 1 : 0));
