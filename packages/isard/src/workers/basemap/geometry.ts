/** A vector tile cut into geometry for the engine: the polygons of the extrusions, the fills, lines and buildings of
 * `vectors()` with their style per feature, made ready for the GPU by the tessellation module */

import type { TileFeature, Value } from '../../basemap/mvt.ts';
import {
  type Context,
  color,
  context,
  filter,
  isFeatureDependent,
  type StyleLayer,
  usesZoom,
  vectorKind,
} from '../../basemap/vectorstyle.ts';
import { GENERATED_ROOF, metresAt, roofNumber } from '../../util/roofs.ts';
import initTess, { tessellateVectorTile } from '../../wasm/isard_tess.js';
import type { Priority, TileMesh, TilePolygons, TileStyles, TileVectors } from '../basemap.worker.ts';
import { aborted, type Renderer, tile, value } from './tiles.ts';
import { inRings } from './trees.ts';

/**
 * The polygons of a tile's features in the renderer's fill layers (each feature once, whichever layers keep it), in
 * Mercator [0, 1]: a ring turning clockwise in tile units (y down) starts a polygon, the others are its holes (the
 * vector tile specification)
 */
export const polygons = async (r: Renderer, z: number, x: number, y: number, id: number, priority?: Priority) => {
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

/** Floats of a styled feature (the engine's `FLOATS`): its color at 0, its size's zooms at 8 and values at 12, its
 * zoom range at 24 (a line's blur at 26, a building's landmark flag there: `LANDMARK_FLOAT`); a fill's pattern at 12 (its place in the icon atlas) and 16 (its pixel
 * ratio), a line's or a building's at 4 and 27, as the page resolves them from their index at 28 or 29 (floats the
 * engine does not keep) */
const STYLE_FLOATS = 32;

/** Where a building's style says it is a landmark (1: drawn as a monument, no office windows, floodlit at night) */
const LANDMARK_FLOAT = 26;

/** OpenMapTiles' classes of points of interest whose building is a landmark */
const LANDMARKS = new Set(['theatre', 'museum', 'place_of_worship', 'castle', 'monument', 'attraction', 'town_hall']);

/** The landmarks of a tile: its points of interest of `LANDMARKS` (x, y interleaved, tile units) */
export const landmarksOf = (layers: Map<string, { features: TileFeature[] }> | undefined): number[] =>
  (layers?.get('poi')?.features ?? [])
    .filter((f) => f.type === 1 && LANDMARKS.has(String(f.properties.class)))
    .flatMap((f) => f.geometry.flat());

/** The bounding box of a ring (x, y interleaved): west, north, east, south */
const boxOf = (ring: readonly number[]): [number, number, number, number] => {
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];

  for (let i = 0; i + 1 < ring.length; i += 2) {
    [x0, y0] = [Math.min(x0, ring[i] ?? 0), Math.min(y0, ring[i + 1] ?? 0)];
    [x1, y1] = [Math.max(x1, ring[i] ?? 0), Math.max(y1, ring[i + 1] ?? 0)];
  }

  return [x0, y0, x1, y1];
};

/** Whether a building's rings (tile units) hold one of the landmarks' points */
export const holdsLandmark = (rings: readonly (readonly number[])[], points: readonly number[]): boolean => {
  if (points.length === 0) return false;

  const [x0, y0, x1, y1] = boxOf(rings[0] ?? []);

  for (let i = 0; i + 1 < points.length; i += 2) {
    const [px, py] = [points[i] ?? 0, points[i + 1] ?? 0];

    if (px >= x0 && px <= x1 && py >= y0 && py <= y1 && inRings(rings, px, py)) return true;
  }

  return false;
};

/** The mean of a ring's corners (its last point left out when it is the first again) */
const middleOf = (ring: readonly number[]): [number, number] => {
  const closed = ring.length > 2 && ring[0] === ring[ring.length - 2] && ring[1] === ring[ring.length - 1];
  const n = Math.max(1, ring.length / 2 - (closed ? 1 : 0));
  let [x, y] = [0, 0];

  for (let i = 0; i < n; i += 1) [x, y] = [x + (ring[i * 2] ?? 0), y + (ring[i * 2 + 1] ?? 0)];

  return [x / n, y / n];
};

/**
 * The buildings of a layer that are landmarks: those holding a landmark's point (`holdsLandmark`), and the parts of
 * those (a building whose middle is inside one of them, or that holds one's middle: the stage tower, the dome). Their
 * walls along each other drawn alike, not one floodlit fighting a dark one as the view moves; a neighbour against a
 * landmark's wall, its middle outside, is none
 */
export const landmarkBuildings = (features: readonly TileFeature[], points: readonly number[]): Set<TileFeature> => {
  const polygons = features.filter((f) => f.type === 3);
  const holding = polygons.filter((f) => holdsLandmark(f.geometry, points));
  const found = new Set(holding);

  holding.forEach((l) => {
    const [lx0, ly0, lx1, ly1] = boxOf(l.geometry[0] ?? []);
    const lm = middleOf(l.geometry[0] ?? []);

    polygons.forEach((f) => {
      if (found.has(f)) return;

      const [x0, y0, x1, y1] = boxOf(f.geometry[0] ?? []);

      if (x1 < lx0 || x0 > lx1 || y1 < ly0 || y0 > ly1) return;
      if (inRings(l.geometry, ...middleOf(f.geometry[0] ?? [])) || inRings(f.geometry, ...lm)) found.add(f);
    });
  });

  return found;
};

/** The features a kind of sublayer draws, by their type (1 point, 2 line, 3 polygon): lines from lines and polygons'
 * rings, circles from points, fills and blocks from polygons */
const DRAWS: Record<NonNullable<ReturnType<typeof vectorKind>>, (type: number) => boolean> = {
  line: (type) => type !== 1,
  circle: (type) => type === 1,
  fill: (type) => type === 3,
  extrusion: (type) => type === 3,
};

/** How the buildings' roofs are made: from their data (`roof:shape`, `roof:height`; flat without), generated where
 * they have none, or all flat */
export type RoofMode = 'data' | 'generated' | 'flat';

/** A building's roof for the engine: its shape's number (0 flat) and height (metres; not a number: as its slopes make
 * it), from its properties (`roof:shape` or `roof_shape`, `roof:height` or `roof_height`) and the `mode` */
export const roofOf = (properties: Record<string, Value>, mode: RoofMode): [number, number] => {
  const name = properties['roof:shape'] ?? properties.roof_shape;
  const given = typeof name === 'string' && name !== 'generated' ? roofNumber(name) : undefined;
  const height = Number(properties['roof:height'] ?? properties.roof_height ?? Number.NaN);
  const fallback = mode === 'generated' ? GENERATED_ROOF : 0;

  return [mode === 'flat' ? 0 : (given ?? fallback), height];
};

/** The last zoom a tile of the deepest level is drawn at (stretched past it) */
const LAST_ZOOM = 24;

/**
 * The zooms a feature shows over by its layer's filter, as MapLibre evaluates a filter (at the whole zoom under the
 * camera's): its filter at each whole zoom of the range a tile of level `z` is drawn over (`z - 1` to `last`), from
 * the first where it holds to past the last (open at the ends of the range, `[0, 0]` for a filter that does not read
 * the zoom); undefined if it holds at none
 */
export const filterZooms = (
  layer: StyleLayer,
  feature: TileFeature,
  z: number,
  last: number,
): [number, number] | undefined => {
  if (!usesZoom(layer.filter)) return filter(layer.filter, context(feature, z)) ? [0, 0] : undefined;

  let from: number | undefined;
  let to = 0;

  for (let k = z - 1; k <= last; k += 1) {
    if (filter(layer.filter, context(feature, k))) {
      from ??= k;
      to = k + 1;
    } else if (from !== undefined) {
      break;
    }
  }

  return from === undefined ? undefined : [from <= z - 1 ? 0 : from, to > last ? 99 : to];
};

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

/** Tile units of a quarter pixel (a tile is drawn 512 pixels across at its zoom): what lines are simplified to */
const SIMPLIFY_EXTENT_SHARE = 1 / 2048;

/**
 * A line with the points dropped that lie within `tolerance` of the line through their neighbours kept (Douglas–
 * Peucker): a sequence of photos every few metres (Panoramax's) drawn as many pieces under a pixel, each as wide as the
 * line, covered a pixel ten times over
 */
export const simplifyLine = (line: readonly number[], tolerance: number): number[] => {
  const count = line.length / 2;

  if (count <= 2) return [...line];

  const keep = new Uint8Array(count);
  const stack: [number, number][] = [[0, count - 1]];
  const square = tolerance * tolerance;

  keep[0] = 1;
  keep[count - 1] = 1;
  while (stack.length > 0) {
    const [a, b] = stack.pop() ?? [0, 0];
    const [ax, ay, bx, by] = [line[a * 2] ?? 0, line[a * 2 + 1] ?? 0, line[b * 2] ?? 0, line[b * 2 + 1] ?? 0];
    const [dx, dy] = [bx - ax, by - ay];
    const length = dx * dx + dy * dy;
    let [far, farthest] = [-1, square];

    for (let i = a + 1; i < b; i += 1) {
      const [px, py] = [(line[i * 2] ?? 0) - ax, (line[i * 2 + 1] ?? 0) - ay];
      // Squared distance to the segment a–b (to a when it is a point)
      const t = length > 0 ? Math.max(0, Math.min(1, (px * dx + py * dy) / length)) : 0;
      const d = (px - t * dx) ** 2 + (py - t * dy) ** 2;

      if (d > farthest) [far, farthest] = [i, d];
    }
    if (far >= 0) {
      keep[far] = 1;
      stack.push([a, far], [far, b]);
    }
  }

  return line.filter((_, i) => keep[i >> 1] === 1);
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
const styleZooms = (z: number, deepest: number): [number, number, number, number] => {
  return z >= deepest ? [z - 0.5, z + 1, z + 3, z + 6] : [z - 0.5, z - 1 / 6, z + 1 / 6, z + 0.5];
};

/**
 * The geometry of a feature of a tile of the source's level in the units of its tile `d` levels deeper at (`ox`, `oy`)
 * among the `2^d × 2^d` it holds (overzoom); undefined if none of it lies in that tile (its points' bounds outside
 * it or along its edge: nothing left once cut to it)
 */
export const overzoomed = (
  geometry: readonly (readonly number[])[],
  extent: number,
  d: number,
  ox: number,
  oy: number,
): number[][] | undefined => {
  const scale = 2 ** d;
  const [x0, y0] = [ox * extent, oy * extent];
  const bounds = [
    Number.POSITIVE_INFINITY,
    Number.POSITIVE_INFINITY,
    Number.NEGATIVE_INFINITY,
    Number.NEGATIVE_INFINITY,
  ];

  geometry.forEach((part) => {
    for (let i = 0; i + 1 < part.length; i += 2) {
      const [px, py] = [(part[i] ?? 0) * scale - x0, (part[i + 1] ?? 0) * scale - y0];

      bounds[0] = Math.min(bounds[0] ?? px, px);
      bounds[1] = Math.min(bounds[1] ?? py, py);
      bounds[2] = Math.max(bounds[2] ?? px, px);
      bounds[3] = Math.max(bounds[3] ?? py, py);
    }
  });

  const [minX = 0, minY = 0, maxX = 0, maxY = 0] = bounds;

  if (maxX <= 0 || maxY <= 0 || minX >= extent || minY >= extent) return undefined;

  return geometry.map((part) => part.map((v, i) => v * scale - (i % 2 === 0 ? x0 : y0)));
};

/**
 * The fills and lines of a tile's features in the renderer's layers, cut to the tile, in Mercator [0, 1], each with
 * its style (color, its opacity folded in; a line's width, its gap folded in as the casing drawn by `draw`, at four
 * zooms over the range the tile is drawn at); with `stylesOnly`, the styles alone. Patterns, outlines and circles are
 * left to the raster path
 */
export const vectors = async (
  r: Renderer,
  {
    z,
    x,
    y,
    deepest = r.maxzoom,
    roofs: roofMode = 'data',
  }: { z: number; x: number; y: number; deepest?: number; roofs?: RoofMode },
  id: number,
  stylesOnly: boolean,
  priority?: Priority,
): Promise<TileVectors | TileStyles | undefined> => {
  // Past the source's deepest level: cut from its tile there
  const d = Math.max(0, z - r.maxzoom);
  const [vz, vx, vy] = [z - d, Math.floor(x / 2 ** d), Math.floor(y / 2 ** d)];
  const [ox, oy] = [x - vx * 2 ** d, y - vy * 2 ** d];
  const url = r.tiles.replace('{z}', String(vz)).replace('{x}', String(vx)).replace('{y}', String(vy));
  const layers = await tile(url, priority);

  if (aborted.has(id)) return undefined;

  const n = 2 ** z;
  const landmarks = landmarksOf(layers);
  /** The landmarks' buildings by source layer, found once for the style layers drawing it */
  const landmarkSets = new Map<readonly TileFeature[], Set<TileFeature>>();
  const landmarksIn = (features: readonly TileFeature[]) => {
    const found =
      landmarkSets.get(features) ?? (landmarks.length > 0 ? landmarkBuildings(features, landmarks) : new Set());

    landmarkSets.set(features, found);

    return found;
  };
  const zooms = styleZooms(z, Math.max(deepest, r.maxzoom));
  // The last whole zoom the tile is drawn at: its own, or every one past the deepest level, where it is stretched
  const last = z >= Math.max(deepest, r.maxzoom) ? LAST_ZOOM : z;
  const fills: Record<
    'points' | 'ringStart' | 'polygonStart' | 'feature' | 'roofs' | 'roofHeights' | 'roofOutlines' | 'roofOutlineStart',
    number[]
  > = {
    points: [],
    ringStart: [],
    polygonStart: [],
    feature: [],
    // Per polygon, its block's roof (`roofOf`; flat for a fill), and the whole outline of a building the tile cuts
    // (its roof built over it: its ridges go on in the next tile)
    roofs: [],
    roofHeights: [],
    roofOutlines: [],
    roofOutlineStart: [],
  };
  const lines: Record<'points' | 'start' | 'feature', number[]> = { points: [], start: [], feature: [] };
  const fillStart: number[] = [];
  const lineStart: number[] = [];
  /** The points of the circle sublayers (Mercator), each with its styled feature, and the first of each sublayer */
  const circles: Record<'points' | 'feature', number[]> = { points: [], feature: [] };
  const circleStart: number[] = [];
  const styles: number[] = [];
  /** The names of the fills' patterns (`fill-pattern`), a styled feature giving its own as its index past one */
  const patterns: string[] = [];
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
    shown: [number, number],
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
    out.splice(24, 2, ...shown);
    if (!outline && ['fill', 'background', 'line', 'fill-extrusion'].includes(layer.type)) {
      // Its pattern in the middle of the tile's zooms: its name's index past one, at 28 for a fill, 29 for a line or a
      // building (the page puts its place in the icon atlas)
      const name = at(`${layer.type}-pattern`, '', (zooms[0] + colorEnd) / 2);

      if (typeof name === 'string' && name) {
        const known = patterns.indexOf(name);

        out[layer.type === 'fill' || layer.type === 'background' ? 28 : 29] =
          (known >= 0 ? known : patterns.push(name) - 1) + 1;
      }
    }
    if (layer.type === 'circle') {
      // A circle's colors in the middle of the tile's zooms: its second color is its stroke's, not the color at the
      // end of the range
      const middle = (zooms[0] + colorEnd) / 2;
      const [r, g, b, a] = color(at('circle-stroke-color', '#000', middle)) ?? [0, 0, 0, 1];

      out.splice(0, 8, ...paintAt(middle), r, g, b, a * Number(at('circle-stroke-opacity', 1, middle)));
    }
    zooms.forEach((zoom, k) => {
      out[8 + k] = zoom;
      // A fill's outline: one pixel wide, as MapLibre draws it
      if (outline) {
        out[12 + k] = 1;

        return;
      }
      // A circle: its radius and stroke width
      if (layer.type === 'circle') {
        out[12 + k] = Math.max(0, Number(at('circle-radius', 5, zoom)) || 0);
        out[16 + k] = zoom;
        out[20 + k] = Math.max(0, Number(at('circle-stroke-width', 0, zoom)) || 0);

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

      // Its blur in the middle of the tile's zooms (CSS pixels), the zoom range's third number
      if (k === 0) out[26] = Math.max(0, Number(at('line-blur', 0, (zooms[0] + colorEnd) / 2)) || 0);

      const width = Number(at('line-width', 1, zoom));
      const gap = Number(at('line-gap-width', 0, zoom));

      out[12 + k] = Math.max(0, gap > 0 ? gap + 2 * width : width);
      // Its offset to the right of the line (CSS pixels), the second size
      out[16 + k] = zoom;
      out[20 + k] = Number(at('line-offset', 0, zoom)) || 0;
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

      clipLine(line, extent).forEach((clipped) => {
        const run = simplifyLine(clipped, extent * SIMPLIFY_EXTENT_SHARE);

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
    circleStart.push(circles.feature.length);

    const kind = vectorKind(layer);
    // A fill's outline, drawn over it as lines of its sublayer (the rings as they come, past the tile's edge cut away:
    // no line along the edge)
    const outlined =
      layer.type === 'fill' &&
      layer.paint?.['fill-outline-color'] !== undefined &&
      layer.paint?.['fill-antialias'] !== false;

    if (!kind) return;
    if (layer.type === 'background') {
      const f = styled(s, layer, { zoom: z, properties: {}, type: 'Unknown' }, empty, [0, 0]);

      if (stylesOnly) return;
      fills.polygonStart.push(fills.ringStart.length);
      fills.feature.push(f);
      fills.roofs.push(0);
      fills.roofHeights.push(Number.NaN);
      fills.roofOutlineStart.push(fills.roofOutlines.length / 2);
      fills.ringStart.push(fills.points.length / 2);
      fills.points.push(x / n, y / n, (x + 1) / n, y / n, (x + 1) / n, (y + 1) / n, x / n, (y + 1) / n);

      return;
    }

    const data = layers?.get(layer['source-layer'] ?? '');

    data?.features.forEach((feature) => {
      if (!DRAWS[kind](feature.type)) return;

      const ctx = context(feature, z);
      const shown = filterZooms(layer, feature, z, last);

      if (!shown) return;

      // In the units of the tile asked for (the same as the source's but past its deepest level)
      const geometry = d > 0 ? overzoomed(feature.geometry, data.extent, d, ox, oy) : feature.geometry;

      if (!geometry) return;

      const f = styled(s, layer, ctx, feature.properties, shown);
      const o = outlined ? styled(s, layer, ctx, feature.properties, shown, true) : -1;

      // A landmark's building or one of its parts (in the source tile's units, as the points)
      if (kind === 'extrusion' && landmarksIn(data.features).has(feature))
        styles[f * STYLE_FLOATS + LANDMARK_FLOAT] = 1;

      if (stylesOnly) return;
      if (kind === 'circle') {
        // Each point inside the tile (one on its edge is the next tile's too: drawn once)
        geometry.forEach((part) => {
          for (let i = 0; i + 1 < part.length; i += 2) {
            const [px = 0, py = 0] = [part[i], part[i + 1]];

            if (px < 0 || py < 0 || px >= data.extent || py >= data.extent) continue;
            circles.points.push(...mercator(px, py, data.extent));
            circles.feature.push(f);
          }
        });

        return;
      }
      if (kind === 'line') {
        // A polygon's rings, closed: its outline
        pushLines(geometry, feature.type === 3, f, data.extent);

        return;
      }
      if (o >= 0) pushLines(geometry, true, o, data.extent);
      let outline = false;
      const [roof, roofHeight] = kind === 'extrusion' ? roofOf(feature.properties, roofMode) : [0, Number.NaN];

      geometry.forEach((ring) => {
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
          fills.roofs.push(roof);
          fills.roofHeights.push(roofHeight);
          fills.roofOutlineStart.push(fills.roofOutlines.length / 2);
          // A building with a roof the tile cuts: its whole outline
          if (roof !== 0 && ring.some((v) => v < 0 || v > data.extent)) {
            for (let i = 0; i + 1 < ring.length; i += 2)
              fills.roofOutlines.push(...mercator(ring[i] ?? 0, ring[i + 1] ?? 0, data.extent));
          }
        }
        fills.ringStart.push(fills.points.length / 2);
        for (let i = 0; i + 1 < clipped.length; i += 2)
          fills.points.push(...mercator(clipped[i] ?? 0, clipped[i + 1] ?? 0, data.extent));
      });
    });
  });
  fillStart.push(fills.polygonStart.length);
  lineStart.push(lines.start.length);
  circleStart.push(circles.feature.length);
  fills.ringStart.push(fills.points.length / 2);
  fills.polygonStart.push(fills.ringStart.length - 1);
  fills.roofOutlineStart.push(fills.roofOutlines.length / 2);
  lines.start.push(lines.points.length / 2);

  if (stylesOnly) return { styles: Float32Array.from(styles), patterns };

  return {
    fills: {
      points: Float64Array.from(fills.points),
      ringStart: Uint32Array.from(fills.ringStart),
      polygonStart: Uint32Array.from(fills.polygonStart),
      feature: Uint32Array.from(fills.feature),
      fillStart: Uint32Array.from(fillStart),
      roofs: Uint8Array.from(fills.roofs),
      roofHeights: Float32Array.from(fills.roofHeights),
      roofOutlines: Float64Array.from(fills.roofOutlines),
      roofOutlineStart: Uint32Array.from(fills.roofOutlineStart),
      // Metres per Mercator unit at the tile's middle (its latitude's)
      roofMetres: metresAt((y + 0.5) / n),
    },
    lines: {
      points: Float64Array.from(lines.points),
      start: Uint32Array.from(lines.start),
      feature: Uint32Array.from(lines.feature),
      lineStart: Uint32Array.from(lineStart),
    },
    circles: {
      points: Float64Array.from(circles.points),
      feature: Uint32Array.from(circles.feature),
      circleStart: Uint32Array.from(circleStart),
    },
    styles: Float32Array.from(styles),
    patterns,
    tile: Float64Array.of(x / n, y / n, (x + 1) / n, (y + 1) / n),
    properties,
    sublayer: Uint16Array.from(sublayer),
  } satisfies TileVectors;
};

/** The tessellation module: where it is, and once loaded whether it works (false: the main thread does its work) */
export const tess: { url?: string; ready?: Promise<boolean> } = {};

/** The tessellation module loaded, once; false without one or if it failed */
export const tessellator = (): Promise<boolean> => {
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
export const tessellate = (out: TileVectors, raised: Uint8Array, prism: boolean): TileMesh | undefined => {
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
      fills.roofs ?? new Uint8Array(),
      fills.roofHeights ?? new Float32Array(),
      fills.roofOutlines ?? new Float64Array(),
      fills.roofOutlineStart ?? new Uint32Array(),
      fills.roofMetres ?? 0,
      prism,
      out.tile ?? new Float64Array(),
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
