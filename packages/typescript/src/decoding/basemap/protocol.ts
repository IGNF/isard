/**
 * The messages between the page and the basemap workers: the work asked of a worker (`BasemapWork`), the other
 * requests (`BasemapRequest`), the answers (`BasemapResponse`) and the tiles they carry.
 */

import type { Job } from '../../cartography/resample.ts';
import type { Value } from '../../data/mvt.ts';
import type { RasterSource, StyleLayer } from '../../style/vectorstyle.ts';
import type { RequestRules } from '../../util/requests.ts';
import type { GridDescription, StreetFlows } from '../../weather/grid-module.ts';
import type { StreetWork } from '../../weather/worker/street.ts';
import type { Sprite } from './tiles.ts';

export type { RasterSource, Sprite };

/** Fetch priority of a request (`fetch`'s `priority`, a hint to the browser) */
export type Priority = 'high' | 'low' | 'auto';

/** A tile's image or labels, asked of a worker; or a tile of another layer decoded: the altitudes of a PNG relief
 * tile, a Mercator tile reprojected from the source images of its plan (keeping `cached` of them) */
export type BasemapWork =
  /** `zoom`: the zoom the style is evaluated at, the widths scaled to the tile's own (`z - 1` by default) */
  | { type: 'render'; key: string; z: number; x: number; y: number; size: number; zoom?: number; priority?: Priority }
  /** The labels of the source's tile `z`, `x`, `y` under the labels' style broadcast as `key` (`vectorStyle`); `zoom`:
   * the zoom the style is evaluated at, past the source's deepest level (`z` by default) */
  | {
      type: 'labels';
      key: string;
      z: number;
      x: number;
      y: number;
      zoom?: number;
      /** The labels in a building given its height (they stand on its roof) */
      roofs?: boolean;
      priority?: Priority;
    }
  /** The polygons of the renderer's layers (buildings), for extrusions */
  | { type: 'polygons'; key: string; z: number; x: number; y: number; priority?: Priority }
  /** Trees scattered over the polygons of the renderer's layers, `spacing[s]` metres apart in layer `s` (0: none), at
   * most `maxTrees` */
  | {
      type: 'trees';
      key: string;
      z: number;
      x: number;
      y: number;
      spacing: number[];
      maxTrees: number;
      priority?: Priority;
    }
  /** The street furniture of the tile (OpenMapTiles' points of interest of the street, benches along the pedestrian
   * streets and the parks' paths), at most `maxObjects` */
  | {
      type: 'furniture';
      key: string;
      z: number;
      x: number;
      y: number;
      maxObjects: number;
      priority?: Priority;
    }
  /** Street lamps along the lines of the renderer's layers, `spacing` metres apart along each street, at most
   * `maxLamps` */
  | {
      type: 'lamps';
      key: string;
      z: number;
      x: number;
      y: number;
      spacing: number;
      maxLamps: number;
      priority?: Priority;
    }
  /** A vector tile of `vectors()` as the engine's task names it (`input`, read by the vector tiles module), prepared
   * for the engine to draw as geometry under the style its layer broadcast (`vectorStyle`, `key`), or its styles alone
   * if the task restyles it (the style's paint changed: the same features, in the same order) */
  | {
      type: 'vectors';
      key: string;
      input: Uint8Array;
      /** Where 3D buildings stand in place of the raised ones (`vectors({ buildings3d })`): boxes meeting the tile,
       * west, south, east and north (degrees) one after the other; a raised building standing in one is left out */
      covered?: number[];
      priority?: Priority;
    }
  /** The wind of a city's streets round the buildings of the renderer's layers (see `StreetWork`) */
  | ({ type: 'street'; key: string } & StreetWork)
  /** A GRIB2 or NetCDF file (fetched from `url`, or its `bytes`) read into grids by the grid module (`module`) */
  | { type: 'grids'; module: string; url?: string; bytes?: ArrayBuffer }
  | { type: 'reproject'; job: Job; cached: number }
  /** The values of a Mercator tile of a COG (its first sample: the relief), from the tiles of its plan */
  | { type: 'values'; job: Job; cached: number };

export type BasemapRequest =
  /** The page's request rules (`setRequestHeaders`, `setAllowedOrigins`) */
  | { type: 'requests'; rules: RequestRules }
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
  | { id: number; labels: TileLabelArrays }
  | { id: number; polygons: TilePolygons }
  | { id: number; trees: Float64Array }
  | { id: number; lamps: Float64Array }
  | { id: number; furniture: Float64Array }
  | { id: number; vectors: TileVectors }
  | { id: number; heights: Float32Array }
  | { id: number; grids: GridDescription[]; values: Float32Array[] }
  | { id: number; street: StreetFlows };

/**
 * A tile's labels as the vector tiles module gives them (`isard_layers::labels::tile::TileLabels`), the higher style
 * layers' first: per label its style layer, its anchor (Mercator), its text's box, its style; the quads of its icon and
 * of its glyphs, a glyph's naming its code point (u0) and its font's number in `fonts` (v0), an icon's at its image's
 * own texels (its image `labelIcons[label]` in `icons`); the bitmaps of the glyphs named (`glyphs`: font number, code
 * point, width, height each), which the page places in the glyph atlas
 */
export interface TileLabelArrays {
  layers: Uint32Array;
  anchors: Float64Array;
  boxes: Float32Array;
  styles: Float32Array;
  quads: Float32Array;
  paths: Float64Array;
  fonts: string[];
  glyphs: Uint32Array;
  bitmaps: Uint8Array;
  labelIcons: Int32Array;
  icons: string[];
}

/** The polygons of a tile in Mercator [0, 1], as the extrusions take them (`PolygonArrays`), and their properties */
export interface TilePolygons {
  arrays: {
    points: Float64Array;
    ringStart: Uint32Array;
    polygonStart: Uint32Array;
    feature: Uint32Array;
  };
  properties: Record<string, Value>[];
}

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
