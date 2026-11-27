/** The label candidates of a tile: the texts and icons of the style's symbol layers, for the page to shape and place */

import type { TileFeature } from '../../data/mvt.ts';
import { lineAnchors, lineBetween, mergeLines } from '../../decoding/basemap/lines.ts';
import type { WorkOf } from '../../decoding/basemap/protocol.ts';
import { aborted, lonLat, type Renderer, shown, tile, value } from '../../decoding/basemap/tiles.ts';
import {
  type CandidateIcon,
  type CandidateOverlap,
  type Context,
  context,
  filter,
  isExpression,
  isFeatureDependent,
  type Json,
  type LabelCandidate,
  labelFont,
  type StyleLayer,
  text,
  zoomStops,
} from '../../style/vectorstyle.ts';
import { httpError, request } from '../../util/fetch.ts';
import { tileUrl } from '../../util/geo.ts';
import { clipLine } from '../clip.ts';
import { glyphAdvances } from '../glyph-ranges.ts';

/** The line kept on each side of a text along it (CSS pixels): half the longest text that follows a line's bends */
const PATH_PIXELS = 300;

/** A character's width in ems where its font's glyphs are not known (no glyph URL, a range that failed to load):
 * Noto Sans' average on street names is near 0.47 */
const GLYPH_EM = 0.47;

/** The glyphs' advances of each range of 256 code points of a font (24 an em), by its URL: read once by the worker */
const advances = new Map<string, Promise<Map<number, number>>>();

/** The advances of the range of a font holding `code`, from the style's glyph URL */
const rangeAdvances = (glyphs: string, font: string, code: number): Promise<Map<number, number>> => {
  const start = Math.floor(code / 256) * 256;
  const url = glyphs.replace('{fontstack}', encodeURIComponent(font)).replace('{range}', `${start}-${start + 255}`);
  const known = advances.get(url);

  if (known) return known;

  // A range that fails is reported by the page, which loads the same one to draw the text; here its characters are
  // measured at GLYPH_EM
  const loading = request(url)
    .then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(httpError(url, r.status))))
    .then(glyphAdvances)
    .catch(() => new Map<number, number>());

  advances.set(url, loading);

  return loading;
};

/**
 * A text's length in ems as MapLibre shapes it on one line: each glyph's advance and `letterSpacing` (ems) after it,
 * GLYPH_EM for a glyph not known. MapLibre places a line's first text by it (`getAnchors`); guessed from the number of
 * characters alone, a text a few percent short is placed where it does not fit (a street's name lost)
 */
const textEms = async (glyphs: string | undefined, font: string, text: string, letterSpacing: number) => {
  const codes = [...text].map((c) => c.codePointAt(0) ?? 32);
  const ranges = await Promise.all(codes.map((code) => (glyphs ? rangeAdvances(glyphs, font, code) : undefined)));

  return codes.reduce((ems, code, i) => {
    const advance = ranges[i]?.get(code);

    return ems + (advance === undefined ? GLYPH_EM : advance / 24) + letterSpacing;
  }, 0);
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

/** Squares across a tile of the grid the buildings are found by */
const ROOF_GRID = 16;

/**
 * The height of the building under a point of a tile (its units), the highest if several: the buildings of the
 * style's `fill-extrusion` layers shown at `zoom`, at their `fill-extrusion-height`; undefined outside them. A label
 * there stands on its roof, not hidden by its walls. The buildings found through a grid of the tile's squares
 */
export const roofsOf = (
  r: Renderer,
  layers: Map<string, { extent: number; features: TileFeature[] }>,
  zoom: number,
): ((px: number, py: number) => number | undefined) => {
  const buildings: { rings: readonly ArrayLike<number>[]; height: number; box: [number, number, number, number] }[] =
    [];
  const cells = new Map<number, number[]>();
  let extent = 4096;

  r.layers.forEach((layer) => {
    if (layer.type !== 'fill-extrusion' || !shown(layer, zoom)) return;

    const data = layers.get(layer['source-layer'] ?? '');

    if (!data) return;
    extent = data.extent;
    for (const f of data.features) {
      const ctx = context(f, zoom);

      if (f.type !== 3 || !filter(layer.filter, ctx)) continue;

      const height = Number(value(layer, 'paint', 'fill-extrusion-height', ctx, 0));

      if (!(height > 0)) continue;

      const box: [number, number, number, number] = [Infinity, Infinity, -Infinity, -Infinity];

      for (const ring of f.geometry)
        for (let i = 0; i + 1 < ring.length; i += 2) {
          const [x, y] = [ring[i] ?? 0, ring[i + 1] ?? 0];

          box[0] = Math.min(box[0], x);
          box[1] = Math.min(box[1], y);
          box[2] = Math.max(box[2], x);
          box[3] = Math.max(box[3], y);
        }
      buildings.push({ rings: f.geometry, height, box });
    }
  });

  const cellOf = (v: number) => Math.max(0, Math.min(ROOF_GRID - 1, Math.floor((v / extent) * ROOF_GRID)));

  buildings.forEach(({ box }, b) => {
    for (let cy = cellOf(box[1]); cy <= cellOf(box[3]); cy++)
      for (let cx = cellOf(box[0]); cx <= cellOf(box[2]); cx++) {
        const k = cy * ROOF_GRID + cx;
        const cell = cells.get(k);

        if (cell) cell.push(b);
        else cells.set(k, [b]);
      }
  });

  /** Whether a point is inside rings (even-odd: the holes left out) */
  const inside = (rings: readonly ArrayLike<number>[], px: number, py: number): boolean => {
    let odd = false;

    for (const ring of rings)
      for (let i = 0, j = ring.length - 2; i + 1 < ring.length; j = i, i += 2) {
        const [xi, yi, xj, yj] = [ring[i] ?? 0, ring[i + 1] ?? 0, ring[j] ?? 0, ring[j + 1] ?? 0];

        if (yi > py !== yj > py && px < ((xj - xi) * (py - yi)) / (yj - yi) + xi) odd = !odd;
      }

    return odd;
  };

  return (px, py) =>
    (cells.get(cellOf(py) * ROOF_GRID + cellOf(px)) ?? []).reduce<number | undefined>((top, b) => {
      const building = buildings[b];

      return building && inside(building.rings, px, py) ? Math.max(top ?? 0, building.height) : top;
    }, undefined);
};

/** A label but its position: the same at each of its places along a line */
type LabelBase = Omit<LabelCandidate, 'lon' | 'lat'>;

/** The tile a label is in: its address and its units across */
interface TileOf {
  z: number;
  x: number;
  y: number;
  extent: number;
}

const lineLength = (line: ArrayLike<number>): number => {
  let length = 0;

  for (let i = 2; i + 1 < line.length; i += 2) {
    length += Math.hypot((line[i] ?? 0) - (line[i - 2] ?? 0), (line[i + 1] ?? 0) - (line[i - 1] ?? 0));
  }

  return length;
};

/** What placing a text along a line needs of it: half its length and its size (tile units, at the labels' zoom) */
interface TextFit {
  half: number;
  size: number;
}

/**
 * A text along a line at MapLibre's places (`getAnchors`): the line cut to the tile, each piece labelled every
 * `spacing` (tile units, widened to the text's length and a quarter spacing for a long text). A piece that comes from
 * the neighbouring tile is labelled from half a spacing at the zoom of the tile's data (past it, `overscaling` times
 * that, a whole number of spacings at twice: from the tile's edge); a piece that starts in the tile from as soon as the
 * text fits, two characters in; a piece too short for that at its middle. Where the text does not fit, the placement
 * refuses it, measuring its glyphs on screen. With `curved`, each carries the line around it, as long before as after
 * (up to `PATH_PIXELS`), for the text to follow its bends. `pixels` is tile units per CSS pixel
 */
const textsAlong = (
  tileOf: TileOf,
  line: ArrayLike<number>,
  base: LabelBase,
  spacing: number,
  { pixels, overscaling, curved }: { pixels: number; overscaling: number; curved: boolean },
  fit: TextFit,
): LabelCandidate[] => {
  const { z, x, y, extent } = tileOf;
  const out: LabelCandidate[] = [];
  const every = spacing - 2 * fit.half < spacing / 4 ? 2 * fit.half + spacing / 4 : spacing;

  // Most lines lie in the tile: cut only those that leave it (the cut allocates its runs)
  let inside = true;

  for (let i = 0; i + 1 < line.length && inside; i += 2) {
    const px = line[i] ?? 0;
    const py = line[i + 1] ?? 0;

    inside = px >= 0 && py >= 0 && px <= extent && py <= extent;
  }

  for (const piece of inside ? [line] : clipLine(line, extent)) {
    const length = lineLength(piece);
    const [x0 = 0, y0 = 0] = [piece[0], piece[1]];
    const continued = x0 <= 0 || y0 <= 0 || x0 >= extent || y0 >= extent;
    const first = continued ? ((every / 2) * overscaling) % every : ((fit.half + 2 * fit.size) * overscaling) % every;
    let anchors = lineAnchors(piece, every, first).filter(([px = 0, py = 0]) => px < extent && py < extent);

    if (anchors.length === 0 && !continued) anchors = lineAnchors(piece, every, length / 2);

    for (const [px = 0, py = 0, ax = 0, ay = 0, bx = 0, by = 0, s = 0] of anchors) {
      const [lon, lat] = lonLat(z, x, y, extent, px, py);
      const [lon1, lat1] = lonLat(z, x, y, extent, bx, by);
      const [lon0, lat0] = lonLat(z, x, y, extent, ax, ay);
      const label: LabelCandidate = { ...base, lon, lat, along: [lon1 - lon0, lat1 - lat0] };

      if (curved) {
        const half = Math.min(s, length - s, PATH_PIXELS * pixels);
        const part = lineBetween(piece, s - half, s + half);
        const path: number[] = [];

        for (let i = 0; i + 1 < part.length; i += 2) {
          path.push(...lonLat(z, x, y, extent, part[i] ?? 0, part[i + 1] ?? 0));
        }
        if (path.length >= 4) label.path = path;
      }
      out.push(label);
    }
  }

  return out;
};

/**
 * A label at the middle of the longest of `lines`. None if that line is shorter than a 32nd of the tile or its middle
 * lies outside the tile (the neighbouring tile labels it)
 */
const middleLabel = (
  tileOf: TileOf,
  lines: readonly ArrayLike<number>[],
  base: LabelBase,
): LabelCandidate | undefined => {
  const { z, x, y, extent } = tileOf;
  let best: ArrayLike<number> | undefined;
  let bestLength = 0;

  for (const line of lines) {
    const length = lineLength(line);

    if (length > bestLength) {
      bestLength = length;
      best = line;
    }
  }
  if (!best || bestLength < extent / 32) return undefined;

  let rest = bestLength / 2;

  for (let i = 2; i + 1 < best.length; i += 2) {
    const [ax, ay, bx, by] = [best[i - 2] ?? 0, best[i - 1] ?? 0, best[i] ?? 0, best[i + 1] ?? 0];
    const d = Math.hypot(bx - ax, by - ay);

    if (d >= rest && d > 0) {
      const [px, py] = [ax + ((bx - ax) * rest) / d, ay + ((by - ay) * rest) / d];

      if (px < 0 || py < 0 || px >= extent || py >= extent) return undefined;

      const [lon, lat] = lonLat(z, x, y, extent, px, py);

      return { ...base, lon, lat };
    }
    rest -= d;
  }

  return undefined;
};

export const labels = async (r: Renderer, work: WorkOf<'labels'>): Promise<LabelCandidate[]> => {
  const { z, x, y, id, priority, zoom = z, roofs = false } = work;
  const url = tileUrl(r.tiles, z, x, y);
  const layers = await tile(url, priority);

  if (!layers || aborted.has(id)) return [];

  const out: LabelCandidate[] = [];
  // Only when the page hides the labels behind the buildings: the buildings of the tile in a grid
  const roofAt = roofs ? roofsOf(r, layers, zoom) : () => undefined;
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

  for (const [index, layer] of r.layers.entries()) {
    const layout = layer.layout ?? {};

    if (layer.type !== 'symbol' || !shown(layer, zoom)) continue;
    if (layout['text-field'] === undefined && layout['icon-image'] === undefined) continue;

    const data = layers.get(layer['source-layer'] ?? '');

    if (!data) continue;

    const zctx: Context = { zoom, properties: {}, type: 'Unknown' };
    const placement = value(layer, 'layout', 'symbol-placement', zctx, 'point') === 'line' ? 'line' : 'point';
    const textAlong =
      placement === 'line' && value(layer, 'layout', 'text-rotation-alignment', zctx, 'auto') !== 'viewport';

    const tileOf: TileOf = { z, x, y, extent: data.extent };
    // Tile units per CSS pixel: a tile is 512 across at its level, twice as many at each zoom past it
    const pixels = data.extent / (512 * 2 ** (zoom - z));
    // The lines of texts along lines, joined by text before they are placed
    const pieces: {
      text: string;
      line: ArrayLike<number>;
      label: { base: LabelBase; spacing: number; size: number; letterSpacing: number };
    }[] = [];

    for (const f of data.features) {
      const ctx = context(f, zoom);

      if (!filter(layer.filter, ctx)) continue;

      const field = text(layout['text-field'], ctx).trim();
      const image = text(layout['icon-image'], ctx).trim();

      if (!field && !image) continue;

      const t = cased(field, value(layer, 'layout', 'text-transform', ctx, 'none'));
      const fonts = value(layer, 'layout', 'text-font', ctx, ['Noto Sans Regular']);
      const font = labelFont(Array.isArray(fonts) && typeof fonts[0] === 'string' ? fonts[0] : 'Noto Sans Regular');
      const base: LabelBase = {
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
            const height = roofAt(px, py);

            out.push({ ...base, lon, lat, ...(height === undefined ? {} : { height }) });
          }
        }
      } else if (!t && placement === 'line') {
        // Icons alone along lines (one-way arrows): every `symbol-spacing` CSS pixels
        const spacing = Number(value(layer, 'layout', 'symbol-spacing', ctx, 250)) * pixels;

        for (const line of f.geometry) {
          for (const [px = 0, py = 0, ax = 0, ay = 0, bx = 0, by = 0] of lineAnchors(line, Math.max(spacing, 1))) {
            if (px < 0 || py < 0 || px >= data.extent || py >= data.extent) continue;

            const [lon, lat] = lonLat(z, x, y, data.extent, px, py);
            const [lon1, lat1] = lonLat(z, x, y, data.extent, bx, by);
            const [lon0, lat0] = lonLat(z, x, y, data.extent, ax, ay);

            out.push({ ...base, lon, lat, along: [lon1 - lon0, lat1 - lat0] });
          }
        }
      } else if (t && placement === 'line') {
        // Placed after the loop, once the layer's lines of the same text are joined; the engine shows the same text
        // once within half a spacing, as MapLibre's `anchorIsTooClose`
        const spacingPixels = Number(value(layer, 'layout', 'symbol-spacing', ctx, 250));
        // As MapLibre's places along the line: the text at its size at zoom 18 (`textMaxSize`), measured once joined
        const label = {
          base: { ...base, repeat: spacingPixels / 2 },
          spacing: spacingPixels * pixels,
          size: Number(value(layer, 'layout', 'text-size', { ...ctx, zoom: 18 }, 16)) * pixels,
          letterSpacing: Number(value(layer, 'layout', 'text-letter-spacing', ctx, 0)) || 0,
        };

        for (const line of f.geometry) pieces.push({ text: t, line, label });
      } else {
        const middle = middleLabel(tileOf, f.geometry, base);

        if (middle) out.push(middle);
      }
    }

    // The tile's data drawn at a deeper zoom (`zoom` past `z`): MapLibre's overscaling
    const along = { pixels, overscaling: 2 ** (zoom - z), curved: textAlong };

    for (const { line, label } of mergeLines(pieces)) {
      const { base, spacing, size, letterSpacing } = label;
      const ems = await textEms(r.glyphs, base.font, base.text, letterSpacing);

      out.push(...textsAlong(tileOf, line, base, spacing, along, { half: (ems * size) / 2, size }));
    }
  }

  return out;
};
