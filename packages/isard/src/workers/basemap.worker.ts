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
 */

import { decode, type TileFeature, type TileLayer, type Value } from '../basemap/mvt.ts';
import { pmtilesTile } from '../basemap/pmtiles.ts';
import { type Job, resampler } from '../basemap/resample.ts';
import { fetchHeights, type PngEncoding, type Surface } from '../basemap/terrain.ts';
import { TREE_NUMBERS } from '../basemap/trees.ts';
import {
  type CandidateIcon,
  type CandidateOverlap,
  type Context,
  color,
  context,
  css,
  evaluate,
  filter,
  isExpression,
  isFeatureDependent,
  type Json,
  type LabelCandidate,
  labelFont,
  type RasterSource,
  type StyleLayer,
  text,
  vectorKind,
  zoomStops,
} from '../basemap/vectorstyle.ts';
import { type HeaderRules, setHeaderRules, withHeaders } from '../engine/requests.ts';
import { latitude, longitude } from '../util/geo.ts';
import { Lru } from '../util/lru.ts';
import initTess, { tessellateVectorTile } from '../wasm/isard_tess.js';

export type { LabelCandidate, RasterSource };

/** Fetch priority of a request (`fetch`'s `priority`, a hint to the browser) */
export type Priority = 'high' | 'low' | 'auto';

/** A tile's image or labels, asked of a worker; or a tile of another layer decoded: the altitudes of a PNG relief
 * tile, a Mercator tile reprojected from the source images of its plan (keeping `cached` of them) */
export type BasemapWork =
  | { type: 'render'; key: string; z: number; x: number; y: number; size: number; priority?: Priority }
  /** `zoom`: the zoom the style is evaluated at, past the source's deepest level (`z` by default) */
  | { type: 'labels'; key: string; z: number; x: number; y: number; zoom?: number; priority?: Priority }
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
  /** The fills and lines of the renderer's layers cut to the tile, for the engine to draw as geometry; `styles`: their
   * style only, the layers' paint changed (the same features, in the same order) */
  | {
      type: 'vectors';
      key: string;
      z: number;
      x: number;
      y: number;
      styles?: boolean;
      /** With the prisms of the fills (a relief under them) */
      prism?: boolean;
      priority?: Priority;
    }
  | { type: 'heights'; url: string; encoding: PngEncoding; floor?: number }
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
  | { id: number; vectors: TileVectors }
  | { id: number; styles: Float32Array }
  | { id: number; heights: Float32Array };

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
  };
  lines: { points: Float64Array; start: Uint32Array; feature: Uint32Array; lineStart: Uint32Array };
  /** The style of each styled feature, `FLOATS` (32) each, as the engine's line layers take it */
  styles: Float32Array;
  /** Its feature's properties (shared by the styled features of one feature) and its sublayer */
  properties: Record<string, Value>[];
  sublayer: Uint16Array;
  /** The geometry made ready for the GPU by the tessellation module (the engine's `setVectorTileMesh`); without it,
   * the engine does that on the main thread */
  mesh?: TileMesh;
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

interface Renderer {
  tiles: string;
  maxzoom: number;
  layers: StyleLayer[];
  rasters: Record<string, RasterSource>;
  sprites: Sprite[];
  /** Fill patterns by icon name, cut from the sprites once */
  patterns: Map<string, OffscreenCanvas | undefined>;
}

/** A sprite of the style: its images by name (`id:name` but in the default sprite) and its sheet */
export interface Sprite {
  image: ImageBitmap;
  icons: Record<string, { x: number; y: number; width: number; height: number; pixelRatio?: number }>;
}

/** An image of the sprites and its sheet */
const spriteIcon = (r: Renderer, name: string) => {
  const sprite = r.sprites.find((sp) => Boolean(sp.icons[name]));
  const icon = sprite?.icons[name];

  return sprite && icon ? { icon, image: sprite.image } : undefined;
};

const renderers = new Map<string, Renderer>();
/** Decoded tiles kept by the pool, shared among its workers (a vector tile always goes to the same worker): some
 * 2 MB each */
const CACHE = 96;
/** Decoded tiles by URL; this worker's share of them, set by the renderers */
const cache = new Lru<string, Promise<Map<string, TileLayer> | undefined>>(CACHE);

/** The decoded tiles one worker of `workers` keeps */
export const cacheShare = (workers: number): number => {
  return Math.max(16, Math.ceil(CACHE / Math.max(1, workers)));
};
/** Requests in progress, and those of them aborted (both forgotten once answered) */
const active = new Set<number>();
const aborted = new Set<number>();
/** The signals of the relief and reprojection requests in progress, aborted with them */
const controllers = new Map<number, AbortController>();

/** Where this worker reads the colors of the relief tiles back */
const heightsSurface: Surface = {};

/** The reprojected rasters' source images this worker keeps, shared by every source */
const reprojection = resampler();

/** Images of the raster sources by URL. An image dropped is freed once settled, after the renders that awaited it have
 * drawn it (they draw without awaiting again) */
const images = new Lru<string, Promise<ImageBitmap | undefined>>(64, (evicted) =>
  evicted.then(
    (bitmap) => setTimeout(() => bitmap?.close(), 0),
    () => undefined,
  ),
);

/** An image of a raster source (shared by every renderer); undefined where the source has none */
const image = (url: string, priority: Priority = 'auto'): Promise<ImageBitmap | undefined> => {
  const hit = images.get(url);

  if (hit) return hit;

  const pending = (async () => {
    // A tile of a PMTiles archive (`pmtiles://…/{z}/{x}/{y}`)
    const archived = pmtilesTile(url);

    if (archived) {
      const bytes = await archived;

      return bytes && createImageBitmap(new Blob([bytes]));
    }

    const init: PriorityInit = { priority };
    const response = await fetch(url, withHeaders(url, init));

    if (response.status === 404 || response.status === 204) return undefined;
    if (!response.ok) throw new Error(`${url}: ${response.status}`);

    return createImageBitmap(await response.blob());
  })();

  pending.catch(() => images.delete(url));
  images.set(url, pending);

  return pending;
};

/** `RequestInit` with the fetch priority, which the TypeScript DOM library may not know yet */
type PriorityInit = RequestInit & { priority?: Priority };

/** A vector tile, decoded (shared by every renderer of its URL); the first request's priority fetches it */
const tile = (url: string, priority: Priority = 'auto'): Promise<Map<string, TileLayer> | undefined> => {
  const hit = cache.get(url);

  if (hit) return hit;

  const pending = (async () => {
    // A tile of a PMTiles archive, ungzipped by the reader
    const archived = pmtilesTile(url);

    if (archived) {
      const bytes = await archived;

      return bytes && decode(bytes);
    }
    for (let attempt = 0; ; attempt += 1) {
      const init: PriorityInit = { priority };
      const response = await fetch(url, withHeaders(url, init));

      if (response.status === 404 || response.status === 204) return undefined;
      if (response.ok) {
        // Every layer: renderers of other subsets share the tile
        return decode(new Uint8Array(await response.arrayBuffer()));
      }
      if (attempt >= 2) throw new Error(`${url}: ${response.status}`);
      await new Promise((r) => setTimeout(r, 400 * (attempt + 1)));
    }
  })();

  pending.catch(() => cache.delete(url));
  cache.set(url, pending);

  return pending;
};

/** The vector tile to draw a raster tile from, and where the raster tile lies in it (tile units) */
const source = (r: Renderer, z: number, x: number, y: number) => {
  const vz = Math.max(0, Math.min(z - 1, r.maxzoom));
  const d = z - vz;
  const n = 2 ** Math.max(0, d);
  const [vx, vy] = d >= 0 ? [Math.floor(x / n), Math.floor(y / n)] : [x, y];
  const url = r.tiles.replace('{z}', String(vz)).replace('{x}', String(vx)).replace('{y}', String(vy));
  // Fraction of the vector tile covered, and the offset in it
  const part = 1 / n;

  return { url, vz, vx, vy, part, ox: (x % n) * part, oy: (y % n) * part };
};

const value = (layer: StyleLayer, group: 'paint' | 'layout', key: string, ctx: Context, fallback: unknown) => {
  const v = layer[group]?.[key];

  if (v === undefined) return fallback;

  // An array that is not an expression is a literal value (`text-font`, `text-offset`, `line-dasharray`)
  const out = Array.isArray(v) && !isExpression(v) ? v : evaluate(v, ctx);

  return out === undefined || out === null ? fallback : out;
};

/** A color with an opacity, for the canvas */
const paint = (c: unknown, opacity: number): string => {
  const rgba = color(c) ?? [0, 0, 0, 1];

  return css([rgba[0], rgba[1], rgba[2], rgba[3] * opacity]);
};

const shown = (layer: StyleLayer, zoom: number): boolean => {
  if (layer.layout?.visibility === 'none') return false;

  return zoom >= (layer.minzoom ?? 0) && zoom < (layer.maxzoom ?? 24);
};

const LINE_CAPS: ReadonlySet<unknown> = new Set<CanvasLineCap>(['butt', 'round', 'square']);
const LINE_JOINS: ReadonlySet<unknown> = new Set<CanvasLineJoin>(['bevel', 'miter', 'round']);

const isLineCap = (value: unknown): value is CanvasLineCap => LINE_CAPS.has(value);
const isLineJoin = (value: unknown): value is CanvasLineJoin => LINE_JOINS.has(value);

/** A style's `line-cap` for the canvas: `butt` if it is none */
const lineCap = (value: unknown): CanvasLineCap => (isLineCap(value) ? value : 'butt');

/** A style's `line-join` for the canvas: `miter` if it is none */
const lineJoin = (value: unknown): CanvasLineJoin => (isLineJoin(value) ? value : 'miter');

/** The image of a fill pattern, cut from the sprite on first use */
const patternImage = (r: Renderer, name: string): OffscreenCanvas | undefined => {
  if (r.patterns.has(name)) return r.patterns.get(name);

  const cut = (): OffscreenCanvas | undefined => {
    const found = spriteIcon(r, name);

    if (!found || !(found.icon.width > 0) || !(found.icon.height > 0)) return undefined;

    const { icon } = found;
    const canvas = new OffscreenCanvas(icon.width, icon.height);

    canvas
      .getContext('2d')
      ?.drawImage(found.image, icon.x, icon.y, icon.width, icon.height, 0, 0, icon.width, icon.height);

    return canvas;
  };
  const image = cut();

  r.patterns.set(name, image);

  return image;
};

/** Canvases free for the next tiles, by size: one per tile being drawn at most */
const canvases = new Map<number, OffscreenCanvas[]>();

/** A blank canvas of `size` pixels and its context, from the free ones if any */
const takeCanvas = (size: number): { canvas: OffscreenCanvas; g: OffscreenCanvasRenderingContext2D } => {
  const canvas = canvases.get(size)?.pop() ?? new OffscreenCanvas(size, size);
  // A canvas on the CPU: its pixels are read back here, in the worker, not on the main thread at the upload
  const g = canvas.getContext('2d', { willReadFrequently: true });

  if (!g) throw new Error('no 2D context');
  // The state a former tile left
  g.setTransform(1, 0, 0, 1, 0, 0);
  g.globalAlpha = 1;
  g.setLineDash([]);
  g.clearRect(0, 0, size, size);

  return { canvas, g };
};

const giveCanvas = (canvas: OffscreenCanvas): void => {
  const free = canvases.get(canvas.width) ?? [];

  canvases.set(canvas.width, free);
  if (free.length < 4) free.push(canvas);
};

/**
 * The image of a drawn canvas, its alpha straight (the engine blends straight alpha). An opaque tile (a background
 * of full opacity, as a basemap's) is moved out of the canvas as it is, premultiplied and straight being the same
 * there; another one is read back unpremultiplied, copied
 */
export const tileImage = (
  canvas: OffscreenCanvas,
  g: OffscreenCanvasRenderingContext2D,
  opaque: boolean,
): Promise<ImageBitmap> => {
  if (opaque) return Promise.resolve(canvas.transferToImageBitmap());

  return createImageBitmap(g.getImageData(0, 0, canvas.width, canvas.height), { premultiplyAlpha: 'none' });
};

const render = async (r: Renderer, z: number, x: number, y: number, size: number, id: number, priority?: Priority) => {
  const s = source(r, z, x, y);
  const layers = await tile(s.url, priority);

  if (aborted.has(id)) return undefined;

  const { canvas, g } = takeCanvas(size);

  try {
    return await draw(r, s, layers, canvas, g, z, x, y, size, id, priority);
  } finally {
    giveCanvas(canvas);
  }
};

const draw = async (
  r: Renderer,
  s: ReturnType<typeof source>,
  layers: Map<string, TileLayer> | undefined,
  canvas: OffscreenCanvas,
  g: OffscreenCanvasRenderingContext2D,
  z: number,
  x: number,
  y: number,
  size: number,
  id: number,
  priority?: Priority,
) => {
  const zoom = Math.max(0, z - 1);
  // CSS pixels to canvas pixels: the tile is 256 CSS pixels across at its zoom
  const px = size / 256;
  let drawn = false;
  /** A background of full opacity covers the tile: every pixel stays opaque */
  let opaque = false;

  for (const layer of r.layers) {
    if (!shown(layer, zoom)) continue;

    const zctx: Context = { zoom, properties: {}, type: 'Unknown' };

    if (layer.type === 'background') {
      const fill = value(layer, 'paint', 'background-color', zctx, '#000');
      const opacity = Number(value(layer, 'paint', 'background-opacity', zctx, 1));

      g.fillStyle = paint(fill, opacity);
      g.fillRect(0, 0, size, size);
      if ((color(fill) ?? [0, 0, 0, 1])[3] * opacity >= 1) opaque = true;
      drawn = true;
      continue;
    }
    if (layer.type === 'raster') {
      const source = layer.source === undefined ? undefined : r.rasters[layer.source];

      if (!source) continue;

      // The canvas covers the Web Mercator tile (z, x, y): a source tile of 512 px covers it from a level coarser
      const rz = Math.max(0, Math.min(z - (source.tileSize >= 512 ? 1 : 0), source.maxzoom));
      const n = 2 ** (z - rz);
      const url = source.tiles
        .replace('{z}', String(rz))
        .replace('{x}', String(Math.floor(x / n)))
        .replace('{y}', String(Math.floor(y / n)));
      const picture = await image(url, priority).catch(() => undefined);

      if (aborted.has(id)) return undefined;
      if (!picture) continue;

      const [w, h] = [picture.width / n, picture.height / n];

      g.globalAlpha = Number(value(layer, 'paint', 'raster-opacity', zctx, 1));
      g.drawImage(picture, (x % n) * w, (y % n) * h, w, h, 0, 0, size, size);
      g.globalAlpha = 1;
      drawn = true;
      continue;
    }

    const data = layers?.get(layer['source-layer'] ?? '');

    if (!data) continue;

    // Tile units to canvas pixels
    const k = size / (data.extent * s.part);
    const [ox, oy] = [s.ox * data.extent, s.oy * data.extent];
    const path = (f: TileFeature, close: boolean) => {
      g.beginPath();
      for (const line of f.geometry) {
        for (let i = 0; i + 1 < line.length; i += 2) {
          const [lx, ly] = [((line[i] ?? 0) - ox) * k, ((line[i + 1] ?? 0) - oy) * k];

          if (i === 0) g.moveTo(lx, ly);
          else g.lineTo(lx, ly);
        }
        if (close) g.closePath();
      }
    };
    // Values that only depend on the zoom are evaluated once for the layer
    const dependent = new Map<string, boolean>();
    const get = (group: 'paint' | 'layout', key: string, ctx: Context, fallback: unknown) => {
      const known = dependent.get(key);
      const d = known ?? isFeatureDependent(layer[group]?.[key]);

      if (known === undefined) dependent.set(key, d);

      return value(layer, group, key, d ? ctx : zctx, fallback);
    };

    for (const f of data.features) {
      const ctx = context(f, zoom);

      if (!filter(layer.filter, ctx)) continue;
      if (layer.type === 'fill-extrusion' && f.type === 3) {
        // Flat, seen from above: its color
        path(f, true);
        g.fillStyle = paint(
          get('paint', 'fill-extrusion-color', ctx, '#000'),
          Number(get('paint', 'fill-extrusion-opacity', ctx, 1)),
        );
        g.fill('evenodd');
        drawn = true;
      } else if (layer.type === 'fill' && f.type === 3) {
        const opacity = Number(get('paint', 'fill-opacity', ctx, 1));
        const pattern = get('paint', 'fill-pattern', ctx, undefined);

        path(f, true);

        const icon = typeof pattern === 'string' ? spriteIcon(r, pattern)?.icon : undefined;
        const image = icon && typeof pattern === 'string' && patternImage(r, pattern);

        if (icon && image) {
          const p = g.createPattern(image, 'repeat');

          if (p) {
            p.setTransform(new DOMMatrix().scale(px / (icon.pixelRatio ?? 1)));
            g.globalAlpha = opacity;
            g.fillStyle = p;
            g.fill('evenodd');
            g.globalAlpha = 1;
          }
        } else {
          g.fillStyle = paint(get('paint', 'fill-color', ctx, '#000'), opacity);
          g.fill('evenodd');

          const outline = get('paint', 'fill-outline-color', ctx, undefined);

          if (outline !== undefined) {
            g.strokeStyle = paint(outline, opacity);
            g.lineWidth = px;
            g.setLineDash([]);
            g.stroke();
          }
        }
        drawn = true;
      } else if (layer.type === 'line' && f.type !== 1) {
        const width = Number(get('paint', 'line-width', ctx, 1));

        if (width <= 0) continue;

        // A gap: two lines on either side of it, drawn as one wide line (the casing of a road, its inside drawn over)
        const gap = Number(get('paint', 'line-gap-width', ctx, 0));

        g.strokeStyle = paint(get('paint', 'line-color', ctx, '#000'), Number(get('paint', 'line-opacity', ctx, 1)));
        g.lineWidth = (gap > 0 ? gap + 2 * width : width) * px;
        g.lineCap = lineCap(get('layout', 'line-cap', ctx, 'butt'));
        g.lineJoin = lineJoin(get('layout', 'line-join', ctx, 'miter'));

        const dash = get('paint', 'line-dasharray', ctx, undefined);

        g.setLineDash(Array.isArray(dash) ? dash.map((d) => Number(d) * width * px) : []);
        path(f, f.type === 3);
        g.stroke();
        drawn = true;
      } else if (layer.type === 'circle' && f.type === 1) {
        const radius = Number(get('paint', 'circle-radius', ctx, 5)) * px;

        g.fillStyle = paint(get('paint', 'circle-color', ctx, '#000'), Number(get('paint', 'circle-opacity', ctx, 1)));

        const stroke = Number(get('paint', 'circle-stroke-width', ctx, 0)) * px;

        g.strokeStyle = paint(
          get('paint', 'circle-stroke-color', ctx, '#000'),
          Number(get('paint', 'circle-stroke-opacity', ctx, 1)),
        );
        g.lineWidth = stroke;
        for (const point of f.geometry) {
          for (let i = 0; i + 1 < point.length; i += 2) {
            g.beginPath();
            g.arc(((point[i] ?? 0) - ox) * k, ((point[i + 1] ?? 0) - oy) * k, radius, 0, 2 * Math.PI);
            g.fill();
            if (stroke > 0) g.stroke();
          }
        }
        drawn = true;
      }
    }
  }
  if (!drawn && !layers) return null;

  return tileImage(canvas, g, opaque);
};

/** How a layer's text or icon (`prefix`) meets the others: allowed to overlap, ignored by the placement */
const overlapOf = (layer: StyleLayer, prefix: 'text' | 'icon', ctx: Context): CandidateOverlap => {
  const allow = Boolean(value(layer, 'layout', `${prefix}-allow-overlap`, ctx, false));
  const ignore = Boolean(value(layer, 'layout', `${prefix}-ignore-placement`, ctx, false));

  if (allow && ignore) return true;
  if (allow) return 'allow';

  return ignore ? 'ignore' : false;
};

/** A pair of numbers of a style value, `fallback` if it is not one */
const pair = (v: unknown, fallback: [number, number]): [number, number] => {
  return Array.isArray(v) ? [Number(v[0] ?? fallback[0]), Number(v[1] ?? fallback[1])] : fallback;
};

/** Top, right, bottom, left of one to four numbers, as CSS's sides */
const sides = (v: unknown): [number, number, number, number] => {
  const n = (Array.isArray(v) ? v : [v]).map((x) => Number(x) || 0);
  const [top = 0, right = top, bottom = top, left = right] = n;

  return [top, right, bottom, left];
};

/** A label's text in the case of its `text-transform` */
const cased = (t: string, transform: unknown): string => {
  if (transform === 'uppercase') return t.toUpperCase();
  if (transform === 'lowercase') return t.toLowerCase();

  return t;
};

/** Points every `spacing` along a line (tile units, x and y interleaved), the first half a spacing in (the middle of a
 * shorter line): each point and the segment it lies on (x, y, x0, y0, x1, y1) */
export const lineAnchors = (line: readonly number[], spacing: number): number[][] => {
  let length = 0;

  for (let i = 2; i + 1 < line.length; i += 2) {
    length += Math.hypot((line[i] ?? 0) - (line[i - 2] ?? 0), (line[i + 1] ?? 0) - (line[i - 1] ?? 0));
  }

  const out: number[][] = [];

  if (!(length > 0) || !(spacing > 0)) return out;

  let next = Math.min(spacing / 2, length / 2);
  let walked = 0;

  for (let i = 2; i + 1 < line.length; i += 2) {
    const [ax, ay, bx, by] = [line[i - 2] ?? 0, line[i - 1] ?? 0, line[i] ?? 0, line[i + 1] ?? 0];
    const d = Math.hypot(bx - ax, by - ay);

    while (d > 0 && next <= walked + d) {
      const t = (next - walked) / d;

      out.push([ax + (bx - ax) * t, ay + (by - ay) * t, ax, ay, bx, by]);
      next += spacing;
    }
    walked += d;
  }

  return out;
};

/**
 * The polygons of a tile's features in the renderer's fill layers (each feature once, whichever layers keep it), in
 * Mercator [0, 1]: a ring turning clockwise in tile units (y down) starts a polygon, the others are its holes (the
 * vector tile specification)
 */
const polygons = async (r: Renderer, z: number, x: number, y: number, id: number, priority?: Priority) => {
  const url = r.tiles.replace('{z}', String(z)).replace('{x}', String(x)).replace('{y}', String(y));
  const layers = await tile(url, priority);
  const out = {
    points: [] as number[],
    ringStart: [] as number[],
    polygonStart: [] as number[],
    feature: [] as number[],
  };
  const properties: Record<string, Value>[] = [];

  if (!layers || aborted.has(id)) return undefined;

  const seen = new Set<TileFeature>();
  const n = 2 ** z;

  r.layers.forEach((layer) => {
    const data = layers.get(layer['source-layer'] ?? '');

    if (!data) return;
    data.features.forEach((f) => {
      if (f.type !== 3 || seen.has(f) || !filter(layer.filter, context(f, z))) return;
      seen.add(f);

      const index = properties.length;

      properties.push(f.properties);
      f.geometry.forEach((ring) => {
        // Twice the signed area: positive for a ring turning clockwise on screen, an outline
        let area = 0;

        for (let i = 0; i + 1 < ring.length; i += 2) {
          const j = (i + 2) % ring.length;

          area += (ring[i] ?? 0) * (ring[j + 1] ?? 0) - (ring[j] ?? 0) * (ring[i + 1] ?? 0);
        }
        if (area === 0) return;
        if (area > 0 || out.polygonStart.length === 0 || out.feature.at(-1) !== index) {
          out.polygonStart.push(out.ringStart.length);
          out.feature.push(index);
        }
        out.ringStart.push(out.points.length / 2);
        for (let i = 0; i + 1 < ring.length; i += 2) {
          out.points.push((x + (ring[i] ?? 0) / data.extent) / n, (y + (ring[i + 1] ?? 0) / data.extent) / n);
        }
      });
    });
  });
  out.ringStart.push(out.points.length / 2);
  out.polygonStart.push(out.ringStart.length - 1);

  return {
    arrays: {
      points: Float64Array.from(out.points),
      ringStart: Uint32Array.from(out.ringStart),
      polygonStart: Uint32Array.from(out.polygonStart),
      feature: Uint32Array.from(out.feature),
    },
    properties,
  } satisfies TilePolygons;
};

/** Floats of a styled feature (the engine's `FLOATS`): its color at 0, its size's zooms at 8 and values at 12 */
const STYLE_FLOATS = 32;

/**
 * A ring cut to the square [0, `extent`] (Sutherland–Hodgman), its points interleaved, unclosed: a polygon lying
 * across the tile's edge keeps its part in the tile, along the edge
 */
export const clipRing = (ring: readonly number[], extent: number): number[] => {
  let points = ring.slice();
  const edges: [axis: 0 | 1, bound: number, inside: (v: number) => boolean][] = [
    [0, 0, (v) => v >= 0],
    [0, extent, (v) => v <= extent],
    [1, 0, (v) => v >= 0],
    [1, extent, (v) => v <= extent],
  ];

  for (const [axis, bound, inside] of edges) {
    const out: number[] = [];
    const n = points.length / 2;

    for (let i = 0; i < n; i += 1) {
      const [ax, ay] = [points[i * 2] ?? 0, points[i * 2 + 1] ?? 0];
      const j = (i + 1) % n;
      const [bx, by] = [points[j * 2] ?? 0, points[j * 2 + 1] ?? 0];
      const [a, b] = axis === 0 ? [ax, bx] : [ay, by];

      if (inside(a)) out.push(ax, ay);
      if (inside(a) !== inside(b)) {
        const t = (bound - a) / (b - a);

        out.push(axis === 0 ? bound : ax + (bx - ax) * t, axis === 0 ? ay + (by - ay) * t : bound);
      }
    }
    points = out;
    if (points.length === 0) break;
  }

  return points;
};

/** A line cut to the square [0, `extent`] (Liang–Barsky per segment): its runs inside, each two points at least */
export const clipLine = (line: readonly number[], extent: number): number[][] => {
  const runs: number[][] = [];
  let run: number[] = [];
  const end = () => {
    if (run.length >= 4) runs.push(run);
    run = [];
  };

  for (let i = 2; i + 1 < line.length; i += 2) {
    const [ax, ay, bx, by] = [line[i - 2] ?? 0, line[i - 1] ?? 0, line[i] ?? 0, line[i + 1] ?? 0];
    const [dx, dy] = [bx - ax, by - ay];
    let [t0, t1] = [0, 1];

    for (const [p, q] of [
      [-dx, ax],
      [dx, extent - ax],
      [-dy, ay],
      [dy, extent - ay],
    ] as const) {
      if (p === 0) {
        if (q < 0) t1 = -1;
      } else if (p < 0) t0 = Math.max(t0, q / p);
      else t1 = Math.min(t1, q / p);
    }
    if (t0 > t1) {
      end();
      continue;
    }
    if (run.length === 0 || t0 > 0) {
      end();
      run.push(ax + dx * t0, ay + dy * t0);
    }
    run.push(ax + dx * t1, ay + dy * t1);
    if (t1 < 1) end();
  }
  end();

  return runs;
};

/** The zooms a tile of level `z` is styled at: the range it is drawn over, and deeper for the deepest level, which
 * the map stretches past it */
const styleZooms = (z: number, maxzoom: number): [number, number, number, number] => {
  return z >= maxzoom ? [z - 0.5, z + 1, z + 3, z + 6] : [z - 0.5, z - 1 / 6, z + 1 / 6, z + 0.5];
};

/**
 * The fills and lines of a tile's features in the renderer's layers, cut to the tile, in Mercator [0, 1], each with
 * its style (color, its opacity folded in; a line's width, its gap folded in as the casing drawn by `draw`, at four
 * zooms over the range the tile is drawn at); with `stylesOnly`, the styles alone. Patterns, outlines and circles are
 * left to the raster path
 */
const vectors = async (
  r: Renderer,
  z: number,
  x: number,
  y: number,
  id: number,
  stylesOnly: boolean,
  priority?: Priority,
) => {
  const url = r.tiles.replace('{z}', String(z)).replace('{x}', String(x)).replace('{y}', String(y));
  const layers = await tile(url, priority);

  if (aborted.has(id)) return undefined;

  const n = 2 ** z;
  const zooms = styleZooms(z, r.maxzoom);
  const fills: Record<'points' | 'ringStart' | 'polygonStart' | 'feature', number[]> = {
    points: [],
    ringStart: [],
    polygonStart: [],
    feature: [],
  };
  const lines: Record<'points' | 'start' | 'feature', number[]> = { points: [], start: [], feature: [] };
  const fillStart: number[] = [];
  const lineStart: number[] = [];
  const styles: number[] = [];
  const properties: Record<string, Value>[] = [];
  const sublayer: number[] = [];
  const empty: Record<string, Value> = {};

  /** A styled feature: its style, properties and sublayer (`outline`: a fill's outline, a line of 1 pixel in its
   * `fill-outline-color`); its number */
  const styled = (
    s: number,
    layer: StyleLayer,
    ctx: Context,
    props: Record<string, Value>,
    outline = false,
  ): number => {
    const at = (key: string, fallback: unknown, zoom: number) => value(layer, 'paint', key, { ...ctx, zoom }, fallback);
    // An opacity of the zoom only is the sublayer's, evaluated at the camera's zoom (the same across tiles of other
    // levels); one of the features is folded into their color
    const opacityKey = `${layer.type}-opacity`;
    const ownOpacity = isFeatureDependent(layer.paint?.[opacityKey]);
    /** The color at a zoom, its own opacity folded in */
    const paintAt = (zoom: number): number[] => {
      const [r, g, b, a] = color(at(outline ? 'fill-outline-color' : `${layer.type}-color`, '#000', zoom)) ?? [
        0, 0, 0, 1,
      ];

      return [r, g, b, a * (ownOpacity ? Number(at(opacityKey, 1, zoom)) : 1)];
    };
    const out = new Array<number>(STYLE_FLOATS).fill(0);

    // The color at the first and at the last zoom of the range the tile is drawn over (at the second for a tile of the
    // source's deepest level, styled over six levels past it: the engine mixes the two up to that zoom, see
    // `u_zoom_colors`): a color interpolated by zoom changes smoothly across tiles of other levels
    const colorEnd = zooms[3] - zooms[0] > 1.5 ? zooms[1] : zooms[3];

    out.splice(0, 8, ...paintAt(zooms[0]), ...paintAt(colorEnd));
    zooms.forEach((zoom, k) => {
      out[8 + k] = zoom;
      // A fill's outline: one pixel wide, as MapLibre draws it
      if (outline) {
        out[12 + k] = 1;

        return;
      }
      // A building: its height and base height (metres) at the same zooms
      if (layer.type === 'fill-extrusion') {
        out[12 + k] = Math.max(0, Number(at('fill-extrusion-height', 0, zoom)) || 0);
        out[16 + k] = zoom;
        out[20 + k] = Math.max(0, Number(at('fill-extrusion-base', 0, zoom)) || 0);

        return;
      }
      if (layer.type !== 'line') return;

      const width = Number(at('line-width', 1, zoom));
      const gap = Number(at('line-gap-width', 0, zoom));

      out[12 + k] = Math.max(0, gap > 0 ? gap + 2 * width : width);
    });
    styles.push(...out);
    properties.push(props);
    sublayer.push(s);

    return properties.length - 1;
  };
  /** A point of the tile in Mercator */
  const mercator = (px: number, py: number, extent: number): [number, number] => [
    (x + px / extent) / n,
    (y + py / extent) / n,
  ];

  /** The parts of a feature as lines of `f` cut to the tile (`closed`: a polygon's rings, each closed: its outline) */
  const pushLines = (geometry: number[][], closed: boolean, f: number, extent: number) => {
    geometry.forEach((part) => {
      const line = closed && part.length >= 2 ? [...part, part[0] ?? 0, part[1] ?? 0] : part;

      clipLine(line, extent).forEach((run) => {
        lines.start.push(lines.points.length / 2);
        lines.feature.push(f);
        for (let i = 0; i + 1 < run.length; i += 2)
          lines.points.push(...mercator(run[i] ?? 0, run[i + 1] ?? 0, extent));
      });
    });
  };

  r.layers.forEach((layer, s) => {
    fillStart.push(fills.polygonStart.length);
    lineStart.push(lines.start.length);

    const kind = vectorKind(layer);
    // A fill's outline, drawn over it as lines of its sublayer (the rings as they come, past the tile's edge cut away:
    // no line along the edge)
    const outlined =
      layer.type === 'fill' &&
      layer.paint?.['fill-outline-color'] !== undefined &&
      layer.paint?.['fill-antialias'] !== false;

    if (!kind) return;
    if (layer.type === 'background') {
      const f = styled(s, layer, { zoom: z, properties: {}, type: 'Unknown' }, empty);

      if (stylesOnly) return;
      fills.polygonStart.push(fills.ringStart.length);
      fills.feature.push(f);
      fills.ringStart.push(fills.points.length / 2);
      fills.points.push(x / n, y / n, (x + 1) / n, y / n, (x + 1) / n, (y + 1) / n, x / n, (y + 1) / n);

      return;
    }

    const data = layers?.get(layer['source-layer'] ?? '');

    data?.features.forEach((feature) => {
      if (kind === 'line' ? feature.type === 1 : feature.type !== 3) return;

      const ctx = context(feature, z);

      if (!filter(layer.filter, ctx)) return;

      const f = styled(s, layer, ctx, feature.properties);
      const o = outlined ? styled(s, layer, ctx, feature.properties, true) : -1;

      if (stylesOnly) return;
      if (kind === 'line') {
        // A polygon's rings, closed: its outline
        pushLines(feature.geometry, feature.type === 3, f, data.extent);

        return;
      }
      if (o >= 0) pushLines(feature.geometry, true, o, data.extent);
      let outline = false;

      feature.geometry.forEach((ring) => {
        // Twice the signed area: positive for a ring turning clockwise on screen, an outline (as `polygons`)
        let area = 0;

        for (let i = 0; i + 1 < ring.length; i += 2) {
          const j = (i + 2) % ring.length;

          area += (ring[i] ?? 0) * (ring[j + 1] ?? 0) - (ring[j] ?? 0) * (ring[i + 1] ?? 0);
        }
        if (area === 0) return;
        // A hole of an outline cut away: dropped
        if (area < 0 && !outline) return;

        const clipped = clipRing(ring, data.extent);

        if (area > 0) outline = clipped.length >= 6;
        if (clipped.length < 6) return;
        if (area > 0) {
          fills.polygonStart.push(fills.ringStart.length);
          fills.feature.push(f);
        }
        fills.ringStart.push(fills.points.length / 2);
        for (let i = 0; i + 1 < clipped.length; i += 2)
          fills.points.push(...mercator(clipped[i] ?? 0, clipped[i + 1] ?? 0, data.extent));
      });
    });
  });
  fillStart.push(fills.polygonStart.length);
  lineStart.push(lines.start.length);
  fills.ringStart.push(fills.points.length / 2);
  fills.polygonStart.push(fills.ringStart.length - 1);
  lines.start.push(lines.points.length / 2);

  if (stylesOnly) return Float32Array.from(styles);

  return {
    fills: {
      points: Float64Array.from(fills.points),
      ringStart: Uint32Array.from(fills.ringStart),
      polygonStart: Uint32Array.from(fills.polygonStart),
      feature: Uint32Array.from(fills.feature),
      fillStart: Uint32Array.from(fillStart),
    },
    lines: {
      points: Float64Array.from(lines.points),
      start: Uint32Array.from(lines.start),
      feature: Uint32Array.from(lines.feature),
      lineStart: Uint32Array.from(lineStart),
    },
    styles: Float32Array.from(styles),
    properties,
    sublayer: Uint16Array.from(sublayer),
  } satisfies TileVectors;
};

/** A number in [0, 1) from four integers, the same for the same ones: where a tree stands in its cell, its size */
export const treeHash = (a: number, b: number, c: number, d: number): number => {
  let h = Math.imul(a ^ 0x9e3779b9, 0x85ebca6b) ^ Math.imul(b ^ 0xc2b2ae35, 0x27d4eb2f);

  h = Math.imul(h ^ (h >>> 15) ^ Math.imul(c, 0x165667b1), 0x2c1b3c6d);
  h = Math.imul(h ^ (h >>> 13) ^ Math.imul(d, 0x297a2d39), 0x297a2d39);

  return ((h ^ (h >>> 16)) >>> 0) / 2 ** 32;
};

/** Whether a point lies in rings (interleaved points, unclosed or closed), even-odd: the holes cut out */
export const inRings = (rings: readonly (readonly number[])[], px: number, py: number): boolean =>
  rings.reduce((inside, ring) => {
    const n = ring.length / 2;
    let crossings = 0;

    for (let i = 0, j = n - 1; i < n; j = i, i += 1) {
      const [xi, yi, xj, yj] = [ring[i * 2] ?? 0, ring[i * 2 + 1] ?? 0, ring[j * 2] ?? 0, ring[j * 2 + 1] ?? 0];

      if (yi > py !== yj > py && px < ((xj - xi) * (py - yi)) / (yj - yi) + xi) crossings += 1;
    }

    return crossings % 2 === 1 ? !inside : inside;
  }, false);

/**
 * Points scattered over a polygon (its rings, tile units) on a jittered grid of `cell` tile units, the grid and the
 * jitter fixed by the tile (`seed`): the same trees whenever the tile is cut again, none twice across tiles (the points
 * past the tile's edge left to its neighbour). Past `maxCells` cells over the polygon (a tile of a coarse level), the
 * cells grow until they are no more. Each point with a number in [0, 1) for its size and heading
 */
export const scatter = (
  rings: readonly (readonly number[])[],
  extent: number,
  spacing: number,
  seed: [number, number, number],
  maxCells = Number.POSITIVE_INFINITY,
): [x: number, y: number, k: number][] => {
  const outer = rings[0] ?? [];
  // The bounds of the outer ring (a loop: a spread of a ring of many points would overflow the call stack)
  const bounds = [
    Number.POSITIVE_INFINITY,
    Number.POSITIVE_INFINITY,
    Number.NEGATIVE_INFINITY,
    Number.NEGATIVE_INFINITY,
  ];

  for (let i = 0; i + 1 < outer.length; i += 2) {
    const [x, y] = [outer[i] ?? 0, outer[i + 1] ?? 0];

    bounds[0] = Math.min(bounds[0] ?? x, x);
    bounds[1] = Math.min(bounds[1] ?? y, y);
    bounds[2] = Math.max(bounds[2] ?? x, x);
    bounds[3] = Math.max(bounds[3] ?? y, y);
  }

  const [x0, y0] = [Math.max(0, bounds[0] ?? 0), Math.max(0, bounds[1] ?? 0)];
  const [x1, y1] = [Math.min(extent, bounds[2] ?? 0), Math.min(extent, bounds[3] ?? 0)];

  if (!(spacing > 0) || x0 >= x1 || y0 >= y1) return [];

  const cells = ((x1 - x0) / spacing) * ((y1 - y0) / spacing);
  const cell = cells > maxCells ? spacing * Math.sqrt(cells / maxCells) : spacing;
  const [cx0, cx1, cy0, cy1] = [
    Math.floor(x0 / cell),
    Math.ceil(x1 / cell),
    Math.floor(y0 / cell),
    Math.ceil(y1 / cell),
  ];
  const [z, x, y] = seed;
  const tileSeed = Math.imul(z + 1, 0x01000193) ^ Math.imul(x, 0x5bd1e995) ^ Math.imul(y, 0x1b873593);

  return Array.from({ length: Math.max(0, cy1 - cy0) }, (_, j) => cy0 + j).flatMap((cy) =>
    Array.from({ length: Math.max(0, cx1 - cx0) }, (_, i) => cx0 + i).flatMap((cx): [number, number, number][] => {
      const px = (cx + treeHash(tileSeed, cx, cy, 1)) * cell;
      const py = (cy + treeHash(tileSeed, cx, cy, 2)) * cell;

      if (px < 0 || py < 0 || px >= extent || py >= extent || !inRings(rings, px, py)) return [];

      return [[px, py, treeHash(tileSeed, cx, cy, 3)]];
    }),
  );
};

/**
 * Trees over the polygons of the renderer's layers in a tile: longitude, latitude, scale (0.75 to 1.25), heading
 * (degrees) and rank (in [0, 1): the page keeps the lowest far from the view) of each, `spacing[s]` metres apart in layer `s` on a jittered grid; past `maxTrees`, thinned evenly
 */
const trees = async (
  r: Renderer,
  z: number,
  x: number,
  y: number,
  id: number,
  spacing: number[],
  maxTrees: number,
  priority?: Priority,
) => {
  const url = r.tiles.replace('{z}', String(z)).replace('{x}', String(x)).replace('{y}', String(y));
  const layers = await tile(url, priority);

  if (!layers || aborted.has(id)) return undefined;

  // Metres across the tile at its middle: the cells in tile units
  const tileMetres = (40075016.686 * Math.cos((latitude((y + 0.5) / 2 ** z) * Math.PI) / 180)) / 2 ** z;
  const found: [x: number, y: number, k: number, extent: number][] = [];

  r.layers.forEach((layer, s) => {
    const metres = spacing[s] ?? 0;
    const data = layers.get(layer['source-layer'] ?? '');

    if (!data || !(metres > 0)) return;

    const cell = (metres / tileMetres) * data.extent;

    data.features.forEach((f) => {
      if (f.type !== 3 || !filter(layer.filter, context(f, z))) return;

      // Its polygons: an outline (clockwise on screen) and the holes after it
      const polygons = f.geometry.reduce<number[][][]>((list, ring) => {
        let area = 0;

        for (let i = 0; i + 1 < ring.length; i += 2) {
          const j = (i + 2) % ring.length;

          area += (ring[i] ?? 0) * (ring[j + 1] ?? 0) - (ring[j] ?? 0) * (ring[i + 1] ?? 0);
        }
        if (area > 0) list.push([ring]);
        else if (area < 0) list.at(-1)?.push(ring);

        return list;
      }, []);

      polygons.forEach((rings) => {
        scatter(rings, data.extent, cell, [z, x, y], maxTrees * 4).forEach(([px, py, k]) => {
          found.push([px, py, k, data.extent]);
        });
      });
    });
  });

  // Too many: one in so many kept, the same ones each time
  const keep = found.length > maxTrees ? maxTrees / found.length : 1;
  const kept = found.filter(([, , k]) => keep >= 1 || treeHash(Math.floor(k * 2 ** 31), z, x, y) < keep);
  const out = new Float64Array(kept.length * TREE_NUMBERS);

  kept.forEach(([px, py, k, extent], i) => {
    const [lon, lat] = lonLat(z, x, y, extent, px, py);
    const rank = treeHash(Math.floor(k * 2 ** 31), 7, 11, 13);

    out.set([lon, lat, 0.75 + 0.5 * k, (k * 7919) % 360, rank], i * TREE_NUMBERS);
  });

  return out;
};

/** Longitude and latitude of a point of tile (z, x, y) in tile units */
const lonLat = (z: number, x: number, y: number, extent: number, px: number, py: number): [number, number] => {
  const n = 2 ** z;

  return [longitude((x + px / extent) / n), latitude((y + py / extent) / n)];
};

/** The icon of a label: its layer's icon properties for the feature */
const iconOf = (
  layer: StyleLayer,
  image: string,
  ctx: Context,
  placement: 'point' | 'line',
  sizeOf: (layer: StyleLayer) => Json,
): CandidateIcon => {
  const alignment = value(layer, 'layout', 'icon-rotation-alignment', ctx, 'auto');
  const fit = String(value(layer, 'layout', 'icon-text-fit', ctx, 'none'));
  const padding = value(layer, 'layout', 'icon-text-fit-padding', ctx, [0, 0, 0, 0]);

  return {
    image,
    size: isFeatureDependent(layer.layout?.['icon-size'])
      ? Number(value(layer, 'layout', 'icon-size', ctx, 1))
      : sizeOf(layer),
    anchor: String(value(layer, 'layout', 'icon-anchor', ctx, 'center')),
    offset: pair(value(layer, 'layout', 'icon-offset', ctx, [0, 0]), [0, 0]),
    rotate: Number(value(layer, 'layout', 'icon-rotate', ctx, 0)) || 0,
    alignment: alignment === 'map' || (alignment === 'auto' && placement === 'line') ? 'map' : 'viewport',
    overlap: overlapOf(layer, 'icon', ctx),
    optional: Boolean(value(layer, 'layout', 'icon-optional', ctx, false)),
    fit: fit === 'width' || fit === 'height' || fit === 'both' ? fit : 'none',
    padding: sides(padding),
    color: String(value(layer, 'paint', 'icon-color', ctx, '#000')),
    opacity: Number(value(layer, 'paint', 'icon-opacity', ctx, 1)),
  };
};

const labels = async (
  r: Renderer,
  z: number,
  x: number,
  y: number,
  id: number,
  priority?: Priority,
  zoom = z,
): Promise<LabelCandidate[]> => {
  const url = r.tiles.replace('{z}', String(z)).replace('{x}', String(x)).replace('{y}', String(y));
  const layers = await tile(url, priority);

  if (!layers || aborted.has(id)) return [];

  const out: LabelCandidate[] = [];
  // The text size of a layer when it depends on the zoom only: legacy stops as they are, an expression as stops
  const sizes = new Map<StyleLayer, Json>();
  const sizeOf = (layer: StyleLayer): Json => {
    const known = sizes.get(layer);

    if (known !== undefined) return known;

    const v = layer.layout?.['text-size'] ?? 16;
    const s = isExpression(v) ? zoomStops(v) : v;

    sizes.set(layer, s);

    return s;
  };
  // The icon size of a layer when it depends on the zoom only, as the text size
  const iconSizes = new Map<StyleLayer, Json>();
  const iconSizeOf = (layer: StyleLayer): Json => {
    const known = iconSizes.get(layer);

    if (known !== undefined) return known;

    const v = layer.layout?.['icon-size'] ?? 1;
    const s = isExpression(v) ? zoomStops(v) : v;

    iconSizes.set(layer, s);

    return s;
  };

  r.layers.forEach((layer, index) => {
    const layout = layer.layout ?? {};

    if (layer.type !== 'symbol' || !shown(layer, zoom)) return;
    if (layout['text-field'] === undefined && layout['icon-image'] === undefined) return;

    const data = layers.get(layer['source-layer'] ?? '');

    if (!data) return;

    const zctx: Context = { zoom, properties: {}, type: 'Unknown' };
    const placement = value(layer, 'layout', 'symbol-placement', zctx, 'point') === 'line' ? 'line' : 'point';
    const textAlong =
      placement === 'line' && value(layer, 'layout', 'text-rotation-alignment', zctx, 'auto') !== 'viewport';

    for (const f of data.features) {
      const ctx = context(f, zoom);

      if (!filter(layer.filter, ctx)) continue;

      const field = text(layout['text-field'], ctx).trim();
      const image = text(layout['icon-image'], ctx).trim();

      if (!field && !image) continue;

      const t = cased(field, value(layer, 'layout', 'text-transform', ctx, 'none'));
      const fonts = value(layer, 'layout', 'text-font', ctx, ['Noto Sans Regular']);
      const font = labelFont(Array.isArray(fonts) && typeof fonts[0] === 'string' ? fonts[0] : 'Noto Sans Regular');
      const base = {
        layer: index,
        text: t,
        font,
        // Zoom stops are kept for the engine; a value of the feature evaluated here
        size: isFeatureDependent(layer.layout?.['text-size'])
          ? Number(value(layer, 'layout', 'text-size', ctx, 16))
          : sizeOf(layer),
        color: String(value(layer, 'paint', 'text-color', ctx, '#000')),
        haloColor: String(value(layer, 'paint', 'text-halo-color', ctx, 'rgba(0,0,0,0)')),
        haloWidth: Number(value(layer, 'paint', 'text-halo-width', ctx, 0)),
        anchor: String(value(layer, 'layout', 'text-anchor', ctx, 'center')),
        offset: pair(value(layer, 'layout', 'text-offset', ctx, [0, 0]), [0, 0]),
        maxWidth: Number(value(layer, 'layout', 'text-max-width', ctx, 10)),
        lineHeight: Number(value(layer, 'layout', 'text-line-height', ctx, 1.2)),
        overlap: overlapOf(layer, 'text', ctx),
        ...(textAlong ? { textAlong } : {}),
        ...(value(layer, 'layout', 'text-optional', ctx, false) ? { textOptional: true } : {}),
        ...(image ? { icon: iconOf(layer, image, ctx, placement, iconSizeOf) } : {}),
      };

      if (f.type === 1) {
        for (const point of f.geometry) {
          for (let i = 0; i + 1 < point.length; i += 2) {
            const [px, py] = [point[i] ?? 0, point[i + 1] ?? 0];

            // Points in the buffer belong to the neighbouring tile
            if (px < 0 || py < 0 || px >= data.extent || py >= data.extent) continue;

            const [lon, lat] = lonLat(z, x, y, data.extent, px, py);

            out.push({ ...base, lon, lat });
          }
        }
      } else if (!t && placement === 'line') {
        // Icons alone along lines (one-way arrows): every `symbol-spacing` CSS pixels (a tile is 512 across at its
        // level, twice as many at each zoom past it)
        const spacing =
          (Number(value(layer, 'layout', 'symbol-spacing', ctx, 250)) * data.extent) / (512 * 2 ** (zoom - z));

        for (const line of f.geometry) {
          for (const [px = 0, py = 0, ax = 0, ay = 0, bx = 0, by = 0] of lineAnchors(line, Math.max(spacing, 1))) {
            if (px < 0 || py < 0 || px >= data.extent || py >= data.extent) continue;

            const [lon, lat] = lonLat(z, x, y, data.extent, px, py);
            const [lon1, lat1] = lonLat(z, x, y, data.extent, bx, by);
            const [lon0, lat0] = lonLat(z, x, y, data.extent, ax, ay);

            out.push({ ...base, lon, lat, along: [lon1 - lon0, lat1 - lat0] });
          }
        }
      } else {
        // The middle of the longest line inside the tile, along it
        let best: number[] | undefined;
        let bestLength = 0;

        for (const line of f.geometry) {
          let length = 0;

          for (let i = 2; i + 1 < line.length; i += 2) {
            length += Math.hypot((line[i] ?? 0) - (line[i - 2] ?? 0), (line[i + 1] ?? 0) - (line[i - 1] ?? 0));
          }
          if (length > bestLength) {
            bestLength = length;
            best = line;
          }
        }
        if (!best || bestLength < data.extent / 32) continue;

        let rest = bestLength / 2;

        for (let i = 2; i + 1 < best.length; i += 2) {
          const [ax, ay, bx, by] = [best[i - 2] ?? 0, best[i - 1] ?? 0, best[i] ?? 0, best[i + 1] ?? 0];
          const d = Math.hypot(bx - ax, by - ay);

          if (d >= rest && d > 0) {
            const [px, py] = [ax + ((bx - ax) * rest) / d, ay + ((by - ay) * rest) / d];

            if (px < 0 || py < 0 || px >= data.extent || py >= data.extent) break;

            const [lon, lat] = lonLat(z, x, y, data.extent, px, py);
            const [lon1, lat1] = lonLat(z, x, y, data.extent, bx, by);
            const [lon0, lat0] = lonLat(z, x, y, data.extent, ax, ay);

            out.push({ ...base, lon, lat, ...(placement === 'line' ? { along: [lon1 - lon0, lat1 - lat0] } : {}) });
            break;
          }
          rest -= d;
        }
      }
    }
  });

  return out;
};

/** The tessellation module: where it is, and once loaded whether it works (false: the main thread does its work) */
const tess: { url?: string; ready?: Promise<boolean> } = {};

/** The tessellation module loaded, once; false without one or if it failed */
const tessellator = (): Promise<boolean> => {
  if (!tess.url) return Promise.resolve(false);

  const ready =
    tess.ready ??
    initTess({ module_or_path: tess.url }).then(
      () => true,
      (error: unknown) => {
        console.warn('isard: the tessellation module failed to load, the main thread does its work', error);

        return false;
      },
    );

  tess.ready = ready;

  return ready;
};

/** A cut tile made ready for the GPU by the tessellation module (`raised`: per sublayer, whether its polygons are
 * extruded into blocks); undefined if it fails (it is then left aside) */
const tessellate = (out: TileVectors, raised: Uint8Array, prism: boolean): TileMesh | undefined => {
  const { fills, lines } = out;

  try {
    const t = tessellateVectorTile(
      fills.points,
      fills.ringStart,
      fills.polygonStart,
      fills.feature,
      fills.fillStart,
      lines.points,
      lines.start,
      lines.feature,
      lines.lineStart,
      raised,
      prism,
    );
    const mesh: TileMesh = {
      vertices: t.vertices(),
      indices: t.indices(),
      fillRanges: t.fillRanges(),
      prism: t.prism(),
      pieces: t.pieces(),
      lineTable: t.lineTable(),
      lineRanges: t.lineRanges(),
      blocks: t.blocks(),
      blockIndices: t.blockIndices(),
      blockRanges: t.blockRanges(),
      bounds: t.bounds(),
    };

    t.free();

    return mesh;
  } catch (error) {
    // A trap leaves the module unusable: the next tiles without it
    console.warn('isard: the tessellation module failed, the main thread does its work', error);
    tess.ready = Promise.resolve(false);

    return undefined;
  }
};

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
  if (data.type === 'heights' || data.type === 'reproject') {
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
      const out = await vectors(r, data.z, data.x, data.y, data.id, data.styles === true, data.priority);

      if (!out) post({ id: data.id, missing: true });
      else if (out instanceof Float32Array) post({ id: data.id, styles: out }, [out.buffer]);
      else {
        const raised = Uint8Array.from(r.layers, (l) => (vectorKind(l) === 'extrusion' ? 1 : 0));
        const mesh = (await tessellator()) ? tessellate(out, raised, data.prism === true) : undefined;
        const { fills, lines } = out;

        post({ id: data.id, vectors: mesh ? { ...out, mesh } : out }, [
          ...[fills.points, fills.ringStart, fills.polygonStart, fills.feature, fills.fillStart].map((a) => a.buffer),
          ...[lines.points, lines.start, lines.feature, lines.lineStart].map((a) => a.buffer),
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
      post({ id: data.id, labels: await labels(r, data.z, data.x, data.y, data.id, data.priority, data.zoom) });
    }
  } catch (error) {
    post({ id: data.id, error: String(error) });
  } finally {
    active.delete(data.id);
    aborted.delete(data.id);
  }
};

/** A tile of another layer: the altitudes of a relief tile, or a reprojected raster tile */
const decodeTile = async (data: Extract<BasemapWork, { type: 'heights' | 'reproject' }> & { id: number }) => {
  const controller = new AbortController();

  controllers.set(data.id, controller);
  try {
    if (data.type === 'heights') {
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
