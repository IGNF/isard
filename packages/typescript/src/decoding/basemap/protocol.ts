/**
 * The messages between the page and the basemap workers: the work asked of a worker (`BasemapWork`), the other
 * requests (`BasemapRequest`), the answers (`BasemapResponse`) and the tiles they carry.
 */

import type { CogRead } from '../../cartography/archives.ts';
import type { RasterSource, StyleLayer } from '../../style/vectorstyle.ts';
import type { RequestRules } from '../../util/requests.ts';
import type { Sprite } from './tiles.ts';

export type { RasterSource, Sprite };

/** Fetch priority of a request (`fetch`'s `priority`, a hint to the browser) */
export type Priority = 'high' | 'low' | 'auto';

/** A tile's image or vectors, asked of a worker; or a tile of another layer decoded: the altitudes of a PNG relief
 * tile, the mosaic of a Mercator tile's source images in another grid, as its plan lays them (keeping `cached` of
 * them; the GPU draws the tile) */
export type BasemapWork =
  /** `zoom`: the zoom the style is evaluated at, the widths scaled to the tile's own (`z - 1` by default) */
  | { type: 'render'; key: string; z: number; x: number; y: number; size: number; zoom?: number; priority?: Priority }
  /** The things a layer of placed things' task (`input`: `isard_layers::city::placed::layer::PlacingTask`, read by the
   * vector tiles module) places in tile `z`/`x`/`y` of the renderer's source (trees and lamps over its style layers) */
  | {
      type: 'place';
      key: string;
      z: number;
      x: number;
      y: number;
      input: Uint8Array<ArrayBuffer>;
      priority?: Priority;
    }
  /** A vector tile of `vectors()` as the engine's task names it (`input`, read by the vector tiles module), prepared
   * for the engine to draw as geometry under the style its layer broadcast (`vectorStyle`, `key`), with its labels if
   * that style has some, or its styles alone if the task restyles it (the style's paint changed: the same features, in
   * the same order) */
  | {
      type: 'vectors';
      key: string;
      input: Uint8Array;
      /** Where 3D buildings stand in place of the raised ones (`vectors({ buildings3d })`): boxes meeting the tile,
       * west, south, east and north (degrees) one after the other; a raised building standing in one is left out */
      covered?: number[];
      priority?: Priority;
    }
  /** The tile of a COG at `url` (`cog://<file>/<level>/<column>/<row>`): an image, or its values (the relief) */
  | { type: 'cog'; url: string; read: CogRead }
  /** The picture of a tile of a NITF file's image (`url`: `nitf://<file>/<image>/{z}/{x}/{y}`), made from the image's
   * blocks by the NITF module; every tile of a file goes to the same worker, which reads the file once */
  | { type: 'nitfTile'; url: string; priority: Priority };

export type BasemapRequest =
  /** The page's request rules (`setRequestHeaders`, `setAllowedOrigins`) */
  | { type: 'requests'; rules: RequestRules }
  /** Where the vector tiles module is, sent to each worker as the pool starts it and loading nothing: the modules a
   * worker loads beside it with the first file it reads (`cartography/module-beside.ts`: archives, NITF) are found
   * from it, on a map without vector tiles too */
  | { type: 'modules'; url: string }
  /** Where the vector tiles module is (`isard_vector_tiles_bg.wasm`, which reads the tiles and prepares them for the
   * engine), loaded with the first tile */
  | { type: 'vectorTilesModule'; url: string }
  /** The page's geodesy module, compiled (the CRSs' projections: `geodesy/module.ts`), the worker's first message */
  | { type: 'geodesy'; module: WebAssembly.Module }
  /** The CRSs the page registered by a proj4 definition since it last sent some (`registerCrs`): their names, and their
   * parameters one after the other, read by the page's texts module. The worker registers them too, reading no text,
   * so that its CRSs are the page's */
  | { type: 'crs'; names: string[]; parameters: Float64Array }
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
  /** The style a vector layer's tasks read from now on, `version`, as its engine broadcast it (`setVectorTileStyle`) */
  | { type: 'vectorStyle'; key: string; version: number; style: Uint8Array }
  | (BasemapWork & { id: number })
  | { type: 'abort'; id: number }
  /** A renderer, or a vector layer's style, no longer used: forgotten */
  | { type: 'drop'; key: string };

export type BasemapResponse =
  | { id: number; image: ImageBitmap }
  | { id: number; missing: true }
  /** A real error; `malformed`: a vector tile the reader refused (the page reports the first one) */
  | { id: number; error: string; malformed?: true }
  /** What a `place` work placed, as the engine takes it (`placedArrived`) */
  | { id: number; placed: BigUint64Array<ArrayBuffer> }
  | { id: number; vectors: TileVectors }
  | { id: number; heights: Float32Array }
  /** A COG's tile as values, `width` × `height` within the file's image */
  | { id: number; values: Float32Array<ArrayBuffer>; width: number; height: number }
  /** A picture's encoded bytes (a NITF image's tile) */
  | { id: number; picture: Uint8Array<ArrayBuffer> };

/**
 * A vector tile prepared for the engine by the vector tiles module, packed into one buffer
 * (`isard_layers::vector_tiles::packed`): its features styled in the layer's style (the sublayers, in their order),
 * cut to the tile in Mercator [0, 1] and made ready for the GPU, with its source tile's MVT bytes if the task asked for
 * them; or its features' styles alone, the task restyling it. The page hands it to the engine as it is (`vectorTileArrived`), with where its patterns are in the icon atlas
 */
export interface TileVectors {
  /** The tile packed, read by the engine where it lies */
  packed: BigUint64Array;
  /** The names of the patterns its styles point at, by their index */
  patterns: string[];
}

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
