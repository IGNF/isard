/** A vector tile drawn into an image with its style (Canvas 2D), for the raster pool */

import type { TileFeature, TileLayer } from '../../data/mvt.ts';
import type { Priority, WorkOf } from '../../decoding/basemap/protocol.ts';
import {
  aborted,
  image,
  paint,
  type Renderer,
  shown,
  source,
  spriteIcon,
  tile,
  value,
} from '../../decoding/basemap/tiles.ts';
import { type Context, color, context, filter, isFeatureDependent } from '../../style/vectorstyle.ts';
import { tileUrl } from '../../util/geo.ts';
import { clamp } from '../../util/math.ts';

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

  if (!g) throw new Error('isard: no 2D context');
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

export const render = async (r: Renderer, work: WorkOf<'render'>) => {
  const { z, x, y, size, id, priority, zoom } = work;

  const s = source(r, z, x, y);
  const layers = await tile(s.url, priority);

  if (aborted.has(id)) return undefined;

  const { canvas, g } = takeCanvas(size);

  try {
    return await draw(r, s, layers, canvas, g, { z, x, y, size, zoom }, id, priority);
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
  { z, x, y, size, zoom: styled }: { z: number; x: number; y: number; size: number; zoom: number | undefined },
  id: number,
  priority?: Priority,
) => {
  // The zoom the style is evaluated at: the view's (as MapLibre styles every tile), else the tile's own
  const own = Math.max(0, z - 1);
  const zoom = styled ?? own;
  // CSS pixels to canvas pixels: the tile is 256 CSS pixels across at its zoom; the widths at the style's zoom, a
  // tile of another level scaled to its own (half as wide a level coarser)
  const tilePx = size / 256;
  const px = tilePx * 2 ** (own - zoom);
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
      const rz = clamp(z - (source.tileSize >= 512 ? 1 : 0), 0, source.maxzoom);
      const n = 2 ** (z - rz);
      const url = tileUrl(source.tiles, rz, Math.floor(x / n), Math.floor(y / n));
      // None there (404, 204): drawn without it; any other failure fails the tile, which the engine asks for again
      // rather than keeping it without this layer
      const picture = await image(url, priority);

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
            p.setTransform(new DOMMatrix().scale(tilePx / (icon.pixelRatio ?? 1)));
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
