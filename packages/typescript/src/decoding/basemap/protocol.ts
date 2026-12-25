/**
 * REMAINDER, deleted with the `render` job (slice 15.4, see `workers/basemap.worker.ts`): the messages between the
 * page and the basemap workers, which only draw vector tiles into images now.
 */

import type { RasterSource, StyleLayer } from '../../style/vectorstyle.ts';
import type { RequestRules } from '../../util/requests.ts';
import type { Priority } from '../tasks.ts';
import type { Sprite } from './tiles.ts';

export type { RasterSource, Sprite };

/** A tile's image, asked of a worker */
export type BasemapWork = {
  type: 'render';
  key: string;
  z: number;
  x: number;
  y: number;
  size: number;
  priority?: Priority;
};

export type BasemapRequest =
  /** The page's request rules (`setRequestHeaders`, `setAllowedOrigins`) */
  | { type: 'requests'; rules: RequestRules }
  /** Where the vector tiles module is (`isard_vector_tiles_bg.wasm`, which reads the tiles and prepares them for the
   * engine), loaded with the first tile */
  | { type: 'vectorTilesModule'; url: string }
  | {
      type: 'init';
      /** Renderers by key: each draws its own layers of the same source */
      key: string;
      tiles: string;
      maxzoom: number;
      layers: StyleLayer[];
      /** The style's raster sources, by name, for its raster layers */
      rasters?: Record<string, RasterSource>;
      /** The style's sprites, for the fill patterns (loaded once by the page) */
      sprites?: Sprite[];
      /** The style's glyph URL (`{fontstack}`, `{range}`), for the lengths of the texts along lines */
      glyphs?: string;
      /** Workers of the pool: each keeps its share of the decoded tiles */
      workers?: number;
      /** The decoded tiles the pool keeps, all its workers together, in megabytes (the map's quality) */
      cached?: number;
    }
  | (BasemapWork & { id: number })
  | { type: 'abort'; id: number }
  /** A renderer no longer used: forgotten */
  | { type: 'drop'; key: string };

export type BasemapResponse =
  | { id: number; image: ImageBitmap }
  | { id: number; missing: true }
  /** A real error; `malformed`: a vector tile the reader refused (the page reports the first one) */
  | { id: number; error: string; malformed?: true };

/** Where a job's tile is (`z`, `x`, `y`), and its request: its id (aborted by the page), its priority */
export interface TileAt {
  z: number;
  x: number;
  y: number;
  id: number;
  priority?: Priority | undefined;
}

/** A work of a type, as a worker receives it: with the id of its request */
export type WorkOf<T extends BasemapWork['type']> = Extract<BasemapWork, { type: T }> & { id: number };

/** Each answer of a union without the id of its request */
type WithoutId<R> = R extends unknown ? Omit<R, 'id'> : never;

/** An answer without the id of its request (the worker adds it) */
export type BasemapReply = WithoutId<BasemapResponse>;
