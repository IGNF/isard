/** The label candidates of a tile: the texts and icons of the style's symbol layers, for the page to shape and place */

import type { TileFeature } from '../../basemap/mvt.ts';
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
} from '../../basemap/vectorstyle.ts';
import { tileUrl } from '../../util/geo.ts';
import type { WorkOf } from './protocol.ts';
import { aborted, lonLat, type Renderer, shown, tile, value } from './tiles.ts';

/** The line kept on each side of a text along it (CSS pixels): half the longest text that follows a line's bends */
const PATH_PIXELS = 300;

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
 * shorter line): each point, the segment it lies on and how far along the line it is (x, y, x0, y0, x1, y1, the
 * distance) */
export const lineAnchors = (line: ArrayLike<number>, spacing: number): number[][] => {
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

      out.push([ax + (bx - ax) * t, ay + (by - ay) * t, ax, ay, bx, by, next]);
      next += spacing;
    }
    walked += d;
  }

  return out;
};

/** The point `offset` (tile units) beside a line's anchor (`lineAnchors`), the `k`th anchor's on one side of the line,
 * the next one's on the other: x, y and its heading facing the line (degrees; y towards the south in the tile) */
export const besideLine = (
  anchor: readonly number[],
  k: number,
  offset: number,
): [x: number, y: number, heading: number] => {
  const [px = 0, py = 0, ax = 0, ay = 0, bx = 0, by = 0] = anchor;
  const length = Math.hypot(bx - ax, by - ay) || 1;
  const sign = k % 2 === 0 ? 1 : -1;
  const [nx, ny] = [(-(by - ay) / length) * sign, ((bx - ax) / length) * sign];

  return [px + nx * offset, py + ny * offset, (Math.atan2(-nx, ny) * 180) / Math.PI];
};

/** The part of a line (tile units, interleaved) from `from` to `to` along it (distances from its start) */
export const lineBetween = (line: ArrayLike<number>, from: number, to: number): number[] => {
  const out: number[] = [];
  let walked = 0;

  for (let i = 2; i + 1 < line.length; i += 2) {
    const [ax, ay, bx, by] = [line[i - 2] ?? 0, line[i - 1] ?? 0, line[i] ?? 0, line[i + 1] ?? 0];
    const d = Math.hypot(bx - ax, by - ay);
    const [s0, s1] = [walked, walked + d];

    walked = s1;
    if (d <= 0 || s1 < from || s0 > to) continue;

    const at = (s: number) => [ax + ((bx - ax) * (s - s0)) / d, ay + ((by - ay) * (s - s0)) / d];

    if (out.length === 0) out.push(...at(Math.max(from, s0)));
    out.push(...at(Math.min(to, s1)));
  }

  return out;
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
            const height = roofAt(px, py);

            out.push({ ...base, lon, lat, ...(height === undefined ? {} : { height }) });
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
      } else if (t && textAlong) {
        // Texts along lines every `symbol-spacing` CSS pixels, each with the line around it, as long before as after
        // (up to `PATH_PIXELS`), for the text to follow its bends; the placement keeps those that fit
        const pixels = data.extent / (512 * 2 ** (zoom - z));
        const spacing = Number(value(layer, 'layout', 'symbol-spacing', ctx, 250)) * pixels;

        for (const line of f.geometry) {
          let length = 0;

          for (let i = 2; i + 1 < line.length; i += 2) {
            length += Math.hypot((line[i] ?? 0) - (line[i - 2] ?? 0), (line[i + 1] ?? 0) - (line[i - 1] ?? 0));
          }
          if (length < data.extent / 32) continue;

          for (const [px = 0, py = 0, ax = 0, ay = 0, bx = 0, by = 0, s = 0] of lineAnchors(
            line,
            Math.max(spacing, 1),
          )) {
            if (px < 0 || py < 0 || px >= data.extent || py >= data.extent) continue;

            const half = Math.min(s, length - s, PATH_PIXELS * pixels);
            const part = lineBetween(line, s - half, s + half);
            const path: number[] = [];

            for (let i = 0; i + 1 < part.length; i += 2)
              path.push(...lonLat(z, x, y, data.extent, part[i] ?? 0, part[i + 1] ?? 0));

            const [lon, lat] = lonLat(z, x, y, data.extent, px, py);
            const [lon1, lat1] = lonLat(z, x, y, data.extent, bx, by);
            const [lon0, lat0] = lonLat(z, x, y, data.extent, ax, ay);

            out.push({ ...base, lon, lat, along: [lon1 - lon0, lat1 - lat0], ...(path.length >= 4 ? { path } : {}) });
          }
        }
      } else {
        // The middle of the longest line inside the tile, along it
        let best: ArrayLike<number> | undefined;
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
