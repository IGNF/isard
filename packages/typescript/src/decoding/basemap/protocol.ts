/**
 * The messages between the page and the basemap workers: the work asked of a worker (`BasemapWork`), the other
 * requests (`BasemapRequest`), the answers (`BasemapResponse`) and the tiles they carry.
 */

import type { Job } from '../../cartography/resample.ts';
import type { RoofMode } from '../../city/roofs.ts';
import type { Value } from '../../data/mvt.ts';
import type { PngEncoding } from '../../relief/terrain.ts';
import type { LabelCandidate, RasterSource, StyleLayer } from '../../style/vectorstyle.ts';
import type { RequestRules } from '../../util/requests.ts';
import type { GridDescription, StreetFlows } from '../../weather/grid-module.ts';
import type { StreetWork } from '../../weather/worker/street.ts';
import type { Sprite } from './tiles.ts';

export type { LabelCandidate, RasterSource, Sprite };

/** Fetch priority of a request (`fetch`'s `priority`, a hint to the browser) */
export type Priority = 'high' | 'low' | 'auto';

/** A tile's image or labels, asked of a worker; or a tile of another layer decoded: the altitudes of a PNG relief
 * tile, a Mercator tile reprojected from the source images of its plan (keeping `cached` of them) */
export type BasemapWork =
  /** `zoom`: the zoom the style is evaluated at, the widths scaled to the tile's own (`z - 1` by default) */
  | { type: 'render'; key: string; z: number; x: number; y: number; size: number; zoom?: number; priority?: Priority }
  /** `zoom`: the zoom the style is evaluated at, past the source's deepest level (`z` by default) */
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
  /** The fills and lines of the renderer's layers cut to the tile, for the engine to draw as geometry; `styles`: their
   * style only, the layers' paint changed (the same features, in the same order). A tile past the source's deepest
   * level is cut from its tile of that level (overzoom); `deepest`, the deepest level asked for (default the
   * source's), is styled past itself, as the map stretches it */
  | {
      type: 'vectors';
      key: string;
      z: number;
      x: number;
      y: number;
      deepest?: number;
      /** How the buildings' roofs are made (`RoofMode`) */
      roofs?: RoofMode;
      /** Where 3D buildings stand in place of the raised ones (`vectors({ buildings3d })`): boxes meeting the tile,
       * west, south, east and north (degrees) one after the other; a raised building standing in one is left out */
      covered?: number[];
      styles?: boolean;
      /** With the prisms of the fills (a relief under them) */
      prism?: boolean;
      priority?: Priority;
    }
  | { type: 'heights'; url: string; encoding: PngEncoding; floor?: number }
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
  /** Where the vector tiles module is (`isard_vector_tiles_bg.wasm`, which reads the tiles and tessellates them), loaded with
   * the first tile */
  | { type: 'vectorTilesModule'; url: string }
  /** The page's geodesy module, compiled (the CRSs' projections: `geodesy/module.ts`), the worker's first message */
  | { type: 'geodesy'; module: WebAssembly.Module }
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
  | { id: number; error: string; malformed?: true }
  | { id: number; labels: LabelCandidate[] }
  | { id: number; polygons: TilePolygons }
  | { id: number; trees: Float64Array }
  | { id: number; lamps: Float64Array }
  | { id: number; furniture: Float64Array }
  | { id: number; vectors: TileVectors }
  | ({ id: number } & TileStyles)
  | { id: number; heights: Float32Array }
  | { id: number; grids: GridDescription[]; values: Float32Array[] }
  | { id: number; street: StreetFlows };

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
 * The geometry of a vector tile for the engine (`setVectorTile`), in Mercator [0, 1], cut to the tile: a styled
 * feature is a feature of the tile in one of the renderer's layers (the sublayers, in their order), numbered layer
 * after layer. The polygons and lines of sublayer `s` are `fillStart[s] .. fillStart[s + 1]` and `lineStart[s] ..
 * lineStart[s + 1]` (one more entry than the renderer's layers)
 */
export interface TileVectors {
  fills: {
    points: Float64Array;
    ringStart: Uint32Array;
    polygonStart: Uint32Array;
    feature: Uint32Array;
    fillStart: Uint32Array;
    /** Per polygon, its block's roof: its shape's number (`RoofShape::number`, 255 generated) and height (metres) */
    roofs?: Uint8Array;
    roofHeights?: Float32Array;
    /** The whole outlines of the buildings the tile cuts (Mercator, interleaved), where each polygon's starts (and the
     * end; an empty one: whole) */
    roofOutlines?: Float64Array;
    roofOutlineStart?: Uint32Array;
    /** Metres per Mercator unit at the tile */
    roofMetres?: number;
  };
  lines: { points: Float64Array; start: Uint32Array; feature: Uint32Array; lineStart: Uint32Array };
  /** The points of the circle sublayers (Mercator), each with its styled feature, and the first of each sublayer (and
   * the end) */
  circles?: { points: Float64Array; feature: Uint32Array; circleStart: Uint32Array };
  /** The style of each styled feature as the vector tiles module evaluates it and the engine's `setVectorTileStyles`
   * takes it (`isard_data::style::TileStyles::to_floats`) */
  styles: Float32Array;
  /** The names of the patterns its styles point at, by their index */
  patterns?: string[];
  /** Where the page placed them in the icon atlas, five numbers each (`patternPlaces`) */
  places?: Float32Array;
  /** The tile's corners (west, north, east, south, Mercator): no wall of a building along its edges, where one cut
   * there goes on in the next tile */
  tile?: Float64Array;
  /** Its feature's properties (shared by the styled features of one feature) and its sublayer */
  properties: Record<string, Value>[];
  sublayer: Uint16Array;
  /** The geometry made ready for the GPU by the vector tiles module (the engine's `setVectorTileMesh`); without it,
   * the engine does that on the main thread */
  mesh?: TileMesh;
}

/** The styles alone of a vector tile's features, restyled (as `TileVectors`'s) */
export interface TileStyles {
  styles: Float32Array;
  patterns: string[];
}

/** A vector tile ready for the GPU, as the vector tiles module makes it (`TessellatedTile`) */
export interface TileMesh {
  /** Fill vertices, as bytes */
  vertices: Uint8Array;
  indices: Uint32Array;
  /** Per sublayer: its top cap and the rest of its prism, first and end of each */
  fillRanges: Uint32Array;
  prism: boolean;
  /** Line pieces, as bytes */
  pieces: Uint8Array;
  /** Feature and length of each line */
  lineTable: Float32Array;
  /** Per sublayer: its pieces, first and end */
  lineRanges: Uint32Array;
  /** Blocks of the extrusion sublayers (buildings), as bytes */
  blocks: Uint8Array;
  blockIndices: Uint32Array;
  /** Per sublayer: its blocks' triangles, first and end */
  blockRanges: Uint32Array;
  /** Min x, min y, max x, max y of the tile's points */
  bounds: Float64Array;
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
