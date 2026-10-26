/**
 * Worker of the vector basemaps: fetches and decodes vector tiles (kept for the tiles that share them), draws their
 * fills, lines and circles with a MapLibre style into images (Canvas 2D, off the main thread) for the raster pool,
 * with the style's raster layers under them, and lists the label candidates of the style's symbol layers (their texts
 * and icons) for the page to shape and place. Extrusions are drawn flat, as fills. Or it cuts the fills, lines and
 * buildings of a tile into geometry for the engine to draw as such (`vectors`), with their style per feature (a
 * building's color, height and base height). It also decodes the
 * altitudes of PNG relief tiles and draws the rasters reprojected from other grids (planned by the page), for the
 * map's other layers.
 *
 * A raster tile of level z covers 256 CSS pixels at map zoom z - 1 (MapLibre's 512 px convention): it is drawn from
 * the vector tile of level z - 1 (or the deepest one the source has), with the style at that zoom.
 *
 * This module answers the page's messages; the jobs are in `./basemap/`: the state they share (`tiles.ts`), the
 * images (`raster.ts`), the labels (`labels.ts`), the geometry (`geometry.ts`), the trees (`trees.ts`).
 */

import type { Value } from '../basemap/mvt.ts';
import { type Job, resampler } from '../basemap/resample.ts';
import { fetchHeights, type PngEncoding, type Surface } from '../basemap/terrain.ts';
import { type LabelCandidate, type RasterSource, type StyleLayer, vectorKind } from '../basemap/vectorstyle.ts';
import { type HeaderRules, setHeaderRules, withHeaders } from '../engine/requests.ts';
import { decodeGrids, type GridDescription, type StreetFlows } from '../grid-module.ts';
import type { RoofMode } from '../util/roofs.ts';
import { furniture } from './basemap/furniture.ts';
import { polygons, tess, tessellate, tessellator, vectors } from './basemap/geometry.ts';
import { labels } from './basemap/labels.ts';
import { lamps } from './basemap/lamps.ts';
import { render } from './basemap/raster.ts';
import { type StreetWork, streetFlowOf } from './basemap/street.ts';
import { aborted, active, cache, cacheShare, renderers, type Sprite } from './basemap/tiles.ts';
import { trees } from './basemap/trees.ts';

export type { LabelCandidate, RasterSource, Sprite };

/** Fetch priority of a request (`fetch`'s `priority`, a hint to the browser) */
export type Priority = 'high' | 'low' | 'auto';

/** A tile's image or labels, asked of a worker; or a tile of another layer decoded: the altitudes of a PNG relief
 * tile, a Mercator tile reprojected from the source images of its plan (keeping `cached` of them) */
export type BasemapWork =
  | { type: 'render'; key: string; z: number; x: number; y: number; size: number; priority?: Priority }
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
  | { type: 'reproject'; job: Job; cached: number };

export type BasemapRequest =
  /** The page's request headers (`setRequestHeaders`) */
  | { type: 'headers'; rules: HeaderRules }
  /** Where the tessellation module is (`isard_tess_bg.wasm`), loaded with the first `vectors` job */
  | { type: 'tess'; url: string }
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
      /** Workers of the pool: each keeps its share of the decoded tiles */
      workers?: number;
    }
  | (BasemapWork & { id: number })
  | { type: 'abort'; id: number }
  /** A renderer no longer used: forgotten */
  | { type: 'drop'; key: string };

export type BasemapResponse =
  | { id: number; image: ImageBitmap }
  | { id: number; missing: true }
  | { id: number; error: string }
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
  /** The style of each styled feature, `FLOATS` (32) each, as the engine's line layers take it */
  styles: Float32Array;
  /** The names of the fills' patterns its styles point at (`resolvePatterns`) */
  patterns?: string[];
  /** The tile's corners (west, north, east, south, Mercator): no wall of a building along its edges, where one cut
   * there goes on in the next tile */
  tile?: Float64Array;
  /** Its feature's properties (shared by the styled features of one feature) and its sublayer */
  properties: Record<string, Value>[];
  sublayer: Uint16Array;
  /** The geometry made ready for the GPU by the tessellation module (the engine's `setVectorTileMesh`); without it,
   * the engine does that on the main thread */
  mesh?: TileMesh;
}

/** The styles alone of a vector tile's features, restyled (as `TileVectors`'s) */
export interface TileStyles {
  styles: Float32Array;
  patterns: string[];
}

/** A vector tile ready for the GPU, as the tessellation module makes it (`TessellatedTile`) */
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

/** The signals of the relief and reprojection requests in progress, aborted with them */
const controllers = new Map<number, AbortController>();

/** Where this worker reads the colors of the relief tiles back */
const heightsSurface: Surface = {};

/** The reprojected rasters' source images this worker keeps, shared by every source */
const reprojection = resampler();

const post = (message: BasemapResponse, transfer: Transferable[] = []) =>
  (self as unknown as Worker).postMessage(message, transfer);

self.onmessage = async ({ data }: MessageEvent<BasemapRequest>) => {
  if (data.type === 'headers') {
    setHeaderRules(data.rules);

    return;
  }
  if (data.type === 'tess') {
    tess.url = data.url;

    return;
  }
  if (data.type === 'init') {
    if (data.workers !== undefined) cache.capacity = cacheShare(data.workers);
    renderers.set(data.key, {
      tiles: data.tiles,
      maxzoom: data.maxzoom,
      layers: data.layers,
      rasters: data.rasters ?? {},
      sprites: data.sprites ?? [],
      patterns: new Map(),
    });

    return;
  }
  if (data.type === 'drop') {
    // Its copy of the sprites
    renderers.get(data.key)?.sprites.forEach((sprite) => {
      sprite.image.close();
    });
    renderers.delete(data.key);

    return;
  }
  if (data.type === 'abort') {
    // An abort that arrives after the answer is ignored
    if (active.has(data.id)) aborted.add(data.id);
    controllers.get(data.id)?.abort();

    return;
  }
  if (data.type === 'heights' || data.type === 'reproject' || data.type === 'grids') {
    await decodeTile(data);

    return;
  }
  active.add(data.id);

  const r = renderers.get(data.key);

  try {
    if (!r) throw new Error(`no renderer ${data.key}`);
    if (data.type === 'render') {
      const image = await render(r, data.z, data.x, data.y, data.size, data.id, data.priority);

      if (image) post({ id: data.id, image }, [image]);
      else post({ id: data.id, missing: true });
    } else if (data.type === 'trees') {
      const out = await trees(r, data.z, data.x, data.y, data.id, data.spacing, data.maxTrees, data.priority);

      if (!out) post({ id: data.id, missing: true });
      else post({ id: data.id, trees: out }, [out.buffer]);
    } else if (data.type === 'furniture') {
      const out = await furniture(r, data.z, data.x, data.y, data.id, data.maxObjects, data.priority);

      if (!out) post({ id: data.id, missing: true });
      else post({ id: data.id, furniture: out }, [out.buffer]);
    } else if (data.type === 'lamps') {
      const out = await lamps(r, data.z, data.x, data.y, data.id, data.spacing, data.maxLamps, data.priority);

      if (!out) post({ id: data.id, missing: true });
      else post({ id: data.id, lamps: out }, [out.buffer]);
    } else if (data.type === 'street') {
      const street = await streetFlowOf(r, data, data.id);

      post(
        { id: data.id, street },
        [street.eastU, street.eastV, street.northU, street.northV].map((a) => a.buffer),
      );
    } else if (data.type === 'polygons') {
      const tilePolygons = await polygons(r, data.z, data.x, data.y, data.id, data.priority);

      if (!tilePolygons) post({ id: data.id, missing: true });
      else {
        const { points, ringStart, polygonStart, feature } = tilePolygons.arrays;

        post({ id: data.id, polygons: tilePolygons }, [
          points.buffer,
          ringStart.buffer,
          polygonStart.buffer,
          feature.buffer,
        ]);
      }
    } else if (data.type === 'vectors') {
      const out = await vectors(r, data, data.id, data.styles === true, data.priority);

      if (!out) post({ id: data.id, missing: true });
      else if (!('fills' in out)) post({ id: data.id, ...out }, [out.styles.buffer]);
      else {
        const raised = Uint8Array.from(r.layers, (l) => (vectorKind(l) === 'extrusion' ? 1 : 0));
        const mesh = (await tessellator()) ? tessellate(out, raised, data.prism === true) : undefined;
        const { fills, lines } = out;

        post({ id: data.id, vectors: mesh ? { ...out, mesh } : out }, [
          ...[fills.points, fills.ringStart, fills.polygonStart, fills.feature, fills.fillStart].map((a) => a.buffer),
          ...[fills.roofs, fills.roofHeights, fills.roofOutlines, fills.roofOutlineStart].flatMap((a) =>
            a ? [a.buffer] : [],
          ),
          ...[lines.points, lines.start, lines.feature, lines.lineStart].map((a) => a.buffer),
          ...(out.circles
            ? [out.circles.points, out.circles.feature, out.circles.circleStart].map((a) => a.buffer)
            : []),
          out.styles.buffer,
          out.sublayer.buffer,
          ...(mesh
            ? [
                mesh.vertices,
                mesh.indices,
                mesh.fillRanges,
                mesh.pieces,
                mesh.lineTable,
                mesh.lineRanges,
                mesh.blocks,
                mesh.blockIndices,
                mesh.blockRanges,
                mesh.bounds,
              ]
            : []
          ).map((a) => a.buffer),
        ]);
      }
    } else {
      post({
        id: data.id,
        labels: await labels(r, data.z, data.x, data.y, data.id, data.priority, data.zoom, data.roofs),
      });
    }
  } catch (error) {
    post({ id: data.id, error: String(error) });
  } finally {
    active.delete(data.id);
    aborted.delete(data.id);
  }
};

/** A file's bytes, with the page's request headers */
const fetchBytes = async (url: string, signal: AbortSignal): Promise<ArrayBuffer> => {
  const response = await fetch(url, withHeaders(url, { signal }));

  if (!response.ok) throw new Error(`${url}: ${response.status}`);

  return response.arrayBuffer();
};

/** A tile of another layer: the altitudes of a relief tile, or a reprojected raster tile; or a file's grids */
const decodeTile = async (data: Extract<BasemapWork, { type: 'heights' | 'reproject' | 'grids' }> & { id: number }) => {
  const controller = new AbortController();

  controllers.set(data.id, controller);
  try {
    if (data.type === 'grids') {
      const { module, url, bytes } = data;
      const file = bytes ?? (url ? await fetchBytes(url, controller.signal) : new ArrayBuffer(0));
      const { grids, values } = await decodeGrids(new Uint8Array(file), module);

      post(
        { id: data.id, grids, values },
        values.map((v) => v.buffer),
      );
    } else if (data.type === 'heights') {
      const heights = await fetchHeights(data.url, data.encoding, data.floor, controller.signal, heightsSurface);

      if (heights) post({ id: data.id, heights }, [heights.buffer]);
      else post({ id: data.id, missing: true });
    } else {
      reprojection.cache.capacity = data.cached;

      const image = await reprojection.draw(data.job, controller.signal);

      if (image) post({ id: data.id, image }, [image]);
      else post({ id: data.id, missing: true });
    }
  } catch (error) {
    post({ id: data.id, error: String(error) });
  } finally {
    controllers.delete(data.id);
  }
};
