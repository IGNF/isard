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
import { request } from '../../util/fetch.ts';
import { metresAt, tileUrl } from '../../util/geo.ts';
import { type RoofMode, roofHeightOf, roofNumber, roofShapeOf } from '../../util/roofs.ts';
import { FLOATS, STYLE } from '../../util/style-floats.ts';
import initTess, { tessellateVectorTile } from '../../wasm/isard_tess.js';
import type { TileAt, TileMesh, TilePolygons, TileStyles, TileVectors, WorkOf } from './protocol.ts';
import { aborted, lonLat, type Renderer, tile, value } from './tiles.ts';
import { inRings } from './trees.ts';

/**
 * The polygons of a tile's features in the renderer's fill layers (each feature once, whichever layers keep it), in
 * Mercator [0, 1]: a ring turning clockwise in tile units (y down) starts a polygon, the others are its holes (the
 * vector tile specification)
 */
export const polygons = async (r: Renderer, work: TileAt) => {
  const { z, x, y, id, priority } = work;

  const url = tileUrl(r.tiles, z, x, y);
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

/** OpenMapTiles' classes of points of interest whose building is a landmark */
const LANDMARKS = new Set(['theatre', 'museum', 'place_of_worship', 'castle', 'monument', 'attraction', 'town_hall']);

/** The landmarks of a tile: its points of interest of `LANDMARKS` (x, y interleaved, tile units) */
export const landmarksOf = (layers: Map<string, { features: TileFeature[] }> | undefined): number[] =>
  (layers?.get('poi')?.features ?? [])
    .filter((f) => f.type === 1 && LANDMARKS.has(String(f.properties.class)))
    .flatMap((f) => f.geometry.flatMap((ring) => Array.from(ring)));

/** The bounding box of a ring (x, y interleaved): west, north, east, south */
const boxOf = (ring: ArrayLike<number>): [number, number, number, number] => {
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];

  for (let i = 0; i + 1 < ring.length; i += 2) {
    [x0, y0] = [Math.min(x0, ring[i] ?? 0), Math.min(y0, ring[i + 1] ?? 0)];
    [x1, y1] = [Math.max(x1, ring[i] ?? 0), Math.max(y1, ring[i + 1] ?? 0)];
  }

  return [x0, y0, x1, y1];
};

/** Whether a building's rings (tile units) hold one of the landmarks' points */
export const holdsLandmark = (rings: readonly ArrayLike<number>[], points: readonly number[]): boolean => {
  if (points.length === 0) return false;

  const [x0, y0, x1, y1] = boxOf(rings[0] ?? []);

  for (let i = 0; i + 1 < points.length; i += 2) {
    const [px, py] = [points[i] ?? 0, points[i + 1] ?? 0];

    if (px >= x0 && px <= x1 && py >= y0 && py <= y1 && inRings(rings, px, py)) return true;
  }

  return false;
};

/** The mean of a ring's corners (its last point left out when it is the first again) */
const middleOf = (ring: ArrayLike<number>): [number, number] => {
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

  if (holding.length === 0) return found;

  // Each building's outline read once (its point lists are views made as they are read): its box and its middle
  const outlines = polygons.map((f) => {
    const outer = f.geometry[0] ?? [];

    return { f, box: boxOf(outer), middle: middleOf(outer) };
  });

  outlines
    .filter(({ f }) => found.has(f))
    .forEach((l) => {
      const [lx0, ly0, lx1, ly1] = l.box;
      const rings = l.f.geometry;

      outlines.forEach(({ f, box: [x0, y0, x1, y1], middle }) => {
        if (found.has(f) || x1 < lx0 || x0 > lx1 || y1 < ly0 || y0 > ly1) return;
        if (inRings(rings, ...middle) || inRings(f.geometry, ...l.middle)) found.add(f);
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

/** A building's roof for the engine: its shape's number (`roofShapeOf`; 0 none) and height (`roofHeightOf`) */
export const roofOf = (properties: Record<string, Value>, mode: RoofMode): [number, number] => {
  const shape = roofShapeOf(properties, mode);

  return [shape === undefined ? 0 : (roofNumber(shape) ?? 0), roofHeightOf(properties)];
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
export const clipRing = (ring: ArrayLike<number>, extent: number): number[] => {
  let points = Array.from(ring);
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
export const simplifyLine = (line: ArrayLike<number>, tolerance: number): number[] => {
  const count = line.length / 2;

  if (count <= 2) return Array.from(line);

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

  return Array.from(line).filter((_, i) => keep[i >> 1] === 1);
};

/** A line cut to the square [0, `extent`] (Liang–Barsky per segment): its runs inside, each two points at least */
export const clipLine = (line: ArrayLike<number>, extent: number): number[][] => {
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
const overzoomed = (
  geometry: readonly ArrayLike<number>[],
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

  return geometry.map((part) => Array.from(part, (v, i) => v * scale - (i % 2 === 0 ? x0 : y0)));
};

/** The styles of a tile's styled features, as `TileStyles` gives them, with their properties and sublayers */
const styleSink = (zooms: [number, number, number, number]) => {
  const styles: number[] = [];
  /** The names of the fills' patterns (`fill-pattern`), a styled feature giving its own as its index past one */
  const patterns: string[] = [];
  const properties: Record<string, Value>[] = [];
  const sublayer: number[] = [];

  /** A styled feature: its style, properties and sublayer (`outline`: a fill's outline, a line of 1 pixel in its
   * `fill-outline-color`); its number */
  const add = (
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
    const out = new Array<number>(FLOATS).fill(0);

    // The color at the first and at the last zoom of the range the tile is drawn over (at the second for a tile of the
    // source's deepest level, styled over six levels past it: the engine mixes the two up to that zoom, see
    // `u_zoom_colors`): a color interpolated by zoom changes smoothly across tiles of other levels
    const colorEnd = zooms[3] - zooms[0] > 1.5 ? zooms[1] : zooms[3];

    out.splice(STYLE.color, 8, ...paintAt(zooms[0]), ...paintAt(colorEnd));
    out.splice(STYLE.range, 2, ...shown);
    if (!outline && ['fill', 'background', 'line', 'fill-extrusion'].includes(layer.type)) {
      // Its pattern in the middle of the tile's zooms: its name's index past one (the page puts its place in the icon
      // atlas)
      const name = at(`${layer.type}-pattern`, '', (zooms[0] + colorEnd) / 2);

      if (typeof name === 'string' && name) {
        const known = patterns.indexOf(name);

        out[layer.type === 'fill' || layer.type === 'background' ? STYLE.fillPattern : STYLE.linePattern] =
          (known >= 0 ? known : patterns.push(name) - 1) + 1;
      }
    }
    if (layer.type === 'circle') {
      // A circle's colors in the middle of the tile's zooms: its second color is its stroke's, not the color at the
      // end of the range
      const middle = (zooms[0] + colorEnd) / 2;
      const [r, g, b, a] = color(at('circle-stroke-color', '#000', middle)) ?? [0, 0, 0, 1];

      out.splice(STYLE.color, 8, ...paintAt(middle), r, g, b, a * Number(at('circle-stroke-opacity', 1, middle)));
    }
    zooms.forEach((zoom, k) => {
      out[STYLE.size + k] = zoom;
      // A fill's outline: one pixel wide, as MapLibre draws it
      if (outline) {
        out[STYLE.size + 4 + k] = 1;

        return;
      }
      // A circle: its radius and stroke width
      if (layer.type === 'circle') {
        out[STYLE.size + 4 + k] = Math.max(0, Number(at('circle-radius', 5, zoom)) || 0);
        out[STYLE.size2 + k] = zoom;
        out[STYLE.size2 + 4 + k] = Math.max(0, Number(at('circle-stroke-width', 0, zoom)) || 0);

        return;
      }
      // A building: its height and base height (metres) at the same zooms
      if (layer.type === 'fill-extrusion') {
        out[STYLE.size + 4 + k] = Math.max(0, Number(at('fill-extrusion-height', 0, zoom)) || 0);
        out[STYLE.size2 + k] = zoom;
        out[STYLE.size2 + 4 + k] = Math.max(0, Number(at('fill-extrusion-base', 0, zoom)) || 0);

        return;
      }
      if (layer.type !== 'line') return;

      // Its blur in the middle of the tile's zooms (CSS pixels)
      if (k === 0) out[STYLE.blur] = Math.max(0, Number(at('line-blur', 0, (zooms[0] + colorEnd) / 2)) || 0);

      const width = Number(at('line-width', 1, zoom));
      const gap = Number(at('line-gap-width', 0, zoom));

      out[STYLE.size + 4 + k] = Math.max(0, gap > 0 ? gap + 2 * width : width);
      // Its offset to the right of the line (CSS pixels), the second size
      out[STYLE.size2 + k] = zoom;
      out[STYLE.size2 + 4 + k] = Number(at('line-offset', 0, zoom)) || 0;
    });
    styles.push(...out);
    properties.push(props);
    sublayer.push(s);

    return properties.length - 1;
  };

  /** A styled feature's building marked a landmark (1: drawn as a monument, no office windows, floodlit at night) */
  const landmark = (f: number) => {
    styles[f * FLOATS + STYLE.landmark] = 1;
  };

  return { add, landmark, styles, patterns, properties, sublayer };
};

/** The fills, lines and circles of the tile (`x`, `y` of `n` across) cut for the engine, sublayer after sublayer */
const geometrySink = (x: number, y: number, n: number) => {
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
  /** The points of the circle sublayers (Mercator), each with its styled feature */
  const circles: Record<'points' | 'feature', number[]> = { points: [], feature: [] };
  /** The first polygon, line and circle of each sublayer */
  const starts: Record<'fill' | 'line' | 'circle', number[]> = { fill: [], line: [], circle: [] };

  /** A point of the tile in Mercator */
  const mercator = (px: number, py: number, extent: number): [number, number] => [
    (x + px / extent) / n,
    (y + py / extent) / n,
  ];

  /** A polygon of styled feature `f` starts, with its roof */
  const polygon = (f: number, roof: number, roofHeight: number) => {
    fills.polygonStart.push(fills.ringStart.length);
    fills.feature.push(f);
    fills.roofs.push(roof);
    fills.roofHeights.push(roofHeight);
    fills.roofOutlineStart.push(fills.roofOutlines.length / 2);
  };

  /** Where each sublayer's polygons, lines and circles end so far (the next one's start) */
  const mark = () => {
    starts.fill.push(fills.polygonStart.length);
    starts.line.push(lines.start.length);
    starts.circle.push(circles.feature.length);
  };

  return {
    /** The next sublayer starts */
    sublayer: mark,
    /** A background: the whole tile filled */
    background: (f: number) => {
      polygon(f, 0, Number.NaN);
      fills.ringStart.push(fills.points.length / 2);
      fills.points.push(x / n, y / n, (x + 1) / n, y / n, (x + 1) / n, (y + 1) / n, x / n, (y + 1) / n);
    },
    /** Each point inside the tile (one on its edge is the next tile's too: drawn once) */
    circles: (geometry: readonly ArrayLike<number>[], f: number, extent: number) => {
      geometry.forEach((part) => {
        for (let i = 0; i + 1 < part.length; i += 2) {
          const [px = 0, py = 0] = [part[i], part[i + 1]];

          if (px < 0 || py < 0 || px >= extent || py >= extent) continue;
          circles.points.push(...mercator(px, py, extent));
          circles.feature.push(f);
        }
      });
    },
    /** The parts of a feature as lines of `f` cut to the tile (`closed`: a polygon's rings, each closed: its outline) */
    lines: (geometry: readonly ArrayLike<number>[], closed: boolean, f: number, extent: number) => {
      geometry.forEach((part) => {
        const line = closed && part.length >= 2 ? [...Array.from(part), part[0] ?? 0, part[1] ?? 0] : part;

        clipLine(line, extent).forEach((clipped) => {
          const run = simplifyLine(clipped, extent * SIMPLIFY_EXTENT_SHARE);

          lines.start.push(lines.points.length / 2);
          lines.feature.push(f);
          for (let i = 0; i + 1 < run.length; i += 2)
            lines.points.push(...mercator(run[i] ?? 0, run[i + 1] ?? 0, extent));
        });
      });
    },
    /** A feature's polygons cut to the tile, with their roof (a building's: the whole outline of one the tile cuts) */
    polygons: (
      geometry: readonly ArrayLike<number>[],
      f: number,
      [roof, roofHeight]: [number, number],
      extent: number,
    ) => {
      let outline = false;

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

        const clipped = clipRing(ring, extent);

        if (area > 0) outline = clipped.length >= 6;
        if (clipped.length < 6) return;
        if (area > 0) {
          polygon(f, roof, roofHeight);
          // A building with a sloped roof the tile cuts: its whole outline (a flat one's as the tile cuts it)
          if (roof > 1 && Array.from(ring).some((v) => v < 0 || v > extent)) {
            for (let i = 0; i + 1 < ring.length; i += 2)
              fills.roofOutlines.push(...mercator(ring[i] ?? 0, ring[i + 1] ?? 0, extent));
          }
        }
        fills.ringStart.push(fills.points.length / 2);
        for (let i = 0; i + 1 < clipped.length; i += 2)
          fills.points.push(...mercator(clipped[i] ?? 0, clipped[i + 1] ?? 0, extent));
      });
    },
    /** The geometry once every sublayer is in, as `TileVectors` takes it (the ends of the last ones closed) */
    done: (): Pick<TileVectors, 'fills' | 'lines' | 'circles' | 'tile'> => {
      mark();
      fills.ringStart.push(fills.points.length / 2);
      fills.polygonStart.push(fills.ringStart.length - 1);
      fills.roofOutlineStart.push(fills.roofOutlines.length / 2);
      lines.start.push(lines.points.length / 2);

      return {
        fills: {
          points: Float64Array.from(fills.points),
          ringStart: Uint32Array.from(fills.ringStart),
          polygonStart: Uint32Array.from(fills.polygonStart),
          feature: Uint32Array.from(fills.feature),
          fillStart: Uint32Array.from(starts.fill),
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
          lineStart: Uint32Array.from(starts.line),
        },
        circles: {
          points: Float64Array.from(circles.points),
          feature: Uint32Array.from(circles.feature),
          circleStart: Uint32Array.from(starts.circle),
        },
        tile: Float64Array.of(x / n, y / n, (x + 1) / n, (y + 1) / n),
      };
    },
  };
};

/**
 * Goes through a tile's features in the renderer's layers as `vectors()` draws them: each one styled, and cut to the
 * tile into `geometry` when given. A tile past the source's deepest level is cut from its tile there (overzoom);
 * undefined if the request was aborted
 */
const cut = async (
  r: Renderer,
  work: WorkOf<'vectors'>,
  geometry?: ReturnType<typeof geometrySink>,
): Promise<ReturnType<typeof styleSink> | undefined> => {
  const { z, x, y, id, priority, deepest = r.maxzoom, roofs: roofMode = 'data', covered = [] } = work;
  // Past the source's deepest level: cut from its tile there
  const d = Math.max(0, z - r.maxzoom);
  const [vz, vx, vy] = [z - d, Math.floor(x / 2 ** d), Math.floor(y / 2 ** d)];
  const [ox, oy] = [x - vx * 2 ** d, y - vy * 2 ** d];
  const layers = await tile(tileUrl(r.tiles, vz, vx, vy), priority);

  if (aborted.has(id)) return undefined;

  const landmarks = landmarksOf(layers);
  /** The landmarks' buildings by source layer, found once for the style layers drawing it */
  const landmarkSets = new Map<readonly TileFeature[], Set<TileFeature>>();
  const landmarksIn = (features: readonly TileFeature[]) => {
    const found =
      landmarkSets.get(features) ?? (landmarks.length > 0 ? landmarkBuildings(features, landmarks) : new Set());

    landmarkSets.set(features, found);

    return found;
  };
  /** Whether a raised building stands where 3D buildings take its place: its first point in a box of `covered` */
  const replaced = (feature: TileFeature, extent: number) => {
    if (covered.length === 0) return false;

    const first = feature.geometry[0];
    const [px, py] = [first?.[0] ?? 0, first?.[1] ?? 0];
    const [lon, lat] = lonLat(vz, vx, vy, extent, px, py);

    for (let i = 0; i + 3 < covered.length; i += 4) {
      if (lon >= (covered[i] ?? 0) && lat >= (covered[i + 1] ?? 0) && lon <= (covered[i + 2] ?? 0)) {
        if (lat <= (covered[i + 3] ?? 0)) return true;
      }
    }

    return false;
  };
  const styled = styleSink(styleZooms(z, Math.max(deepest, r.maxzoom)));
  // The last whole zoom the tile is drawn at: its own, or every one past the deepest level, where it is stretched
  const last = z >= Math.max(deepest, r.maxzoom) ? LAST_ZOOM : z;

  r.layers.forEach((layer, s) => {
    geometry?.sublayer();

    const kind = vectorKind(layer);
    // A fill's outline, drawn over it as lines of its sublayer (the rings as they come, past the tile's edge cut away:
    // no line along the edge)
    const outlined =
      layer.type === 'fill' &&
      layer.paint?.['fill-outline-color'] !== undefined &&
      layer.paint?.['fill-antialias'] !== false;

    if (!kind) return;
    if (layer.type === 'background') {
      // Styled even without geometry: the restyled styles number the same features
      const f = styled.add(s, layer, { zoom: z, properties: {}, type: 'Unknown' }, {}, [0, 0]);

      geometry?.background(f);

      return;
    }

    const data = layers?.get(layer['source-layer'] ?? '');

    data?.features.forEach((feature) => {
      if (!DRAWS[kind](feature.type)) return;

      if (kind === 'extrusion' && replaced(feature, data.extent)) return;

      const ctx = context(feature, z);
      const shown = filterZooms(layer, feature, z, last);

      if (!shown) return;

      // In the units of the tile asked for (the same as the source's but past its deepest level)
      const parts = d > 0 ? overzoomed(feature.geometry, data.extent, d, ox, oy) : feature.geometry;

      if (!parts) return;

      const f = styled.add(s, layer, ctx, feature.properties, shown);
      const o = outlined ? styled.add(s, layer, ctx, feature.properties, shown, true) : -1;

      // A landmark's building or one of its parts (in the source tile's units, as the points)
      if (kind === 'extrusion' && landmarksIn(data.features).has(feature)) styled.landmark(f);
      if (!geometry) return;
      if (kind === 'circle') {
        geometry.circles(parts, f, data.extent);

        return;
      }
      if (kind === 'line') {
        // A polygon's rings, closed: its outline
        geometry.lines(parts, feature.type === 3, f, data.extent);

        return;
      }
      if (o >= 0) geometry.lines(parts, true, o, data.extent);

      const roof: [number, number] = kind === 'extrusion' ? roofOf(feature.properties, roofMode) : [0, Number.NaN];

      geometry.polygons(parts, f, roof, data.extent);
    });
  });

  return styled;
};

/** The styles alone of a tile's features in the renderer's layers, as `tileVectors` gives them (its paint changed:
 * the same features, in the same order) */
export const tileStyles = async (r: Renderer, work: WorkOf<'vectors'>): Promise<TileStyles | undefined> => {
  const styled = await cut(r, work);

  return styled && { styles: Float32Array.from(styled.styles), patterns: styled.patterns };
};

/**
 * The fills, lines, circles and buildings of a tile's features in the renderer's layers, cut to the tile, in Mercator
 * [0, 1], each with its style (color, its opacity folded in; a line's width, its gap folded in as the casing drawn by
 * `draw`; at four zooms over the range the tile is drawn at)
 */
export const tileVectors = async (r: Renderer, work: WorkOf<'vectors'>): Promise<TileVectors | undefined> => {
  const geometry = geometrySink(work.x, work.y, 2 ** work.z);
  const styled = await cut(r, work, geometry);

  if (!styled) return undefined;

  return {
    ...geometry.done(),
    styles: Float32Array.from(styled.styles),
    patterns: styled.patterns,
    properties: styled.properties,
    sublayer: Uint16Array.from(styled.sublayer),
  } satisfies TileVectors;
};

/** The tessellation module: where it is, and once loaded whether it works (false: the main thread does its work) */
export const tess: { url?: string; ready?: Promise<boolean> } = {};

/** The tessellation module loaded, once; false without one or if it failed */
export const tessellator = (): Promise<boolean> => {
  if (!tess.url) return Promise.resolve(false);

  const ready =
    tess.ready ??
    initTess({ module_or_path: request(tess.url) }).then(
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
