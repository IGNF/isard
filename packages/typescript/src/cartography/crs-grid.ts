/**
 * The grid of a projected CRS over the map (`GeoMap.addCrsGrid`): Lambert-93's kilometric grid by default, its lines
 * every round step of the CRS's metres (1, 2 or 5 times a power of ten, fitted to the zoom), labelled with their
 * coordinate, made again as the camera stops. The lines are the CRS's straight lines, curved on the Mercator map, kept
 * to the CRS's area of use (Lambert-93's mainland France), whose rectangle in the CRS may be shaded under them.
 */

import type { FillLayer, LineLayer } from '../data/features.api.ts';
import type { Feature } from '../data/features.ts';
import { areaOfUse, type CrsLike, forwardMany, getCrs, inverseMany } from '../geodesy/crs.ts';
import type { GeoMap } from '../map.ts';
import { roundLength } from '../ui/scale.ts';
import { CAP_LATITUDE } from './grid.ts';
import type { SymbolLayer } from './symbols.ts';

export interface CrsGridOptions {
  /** The CRS (default `'EPSG:2154'`, Lambert-93) */
  crs?: CrsLike;
  /** The step between two lines, in the CRS's units (default: fitted to the zoom, some 150 CSS pixels) */
  spacing?: number;
  /** Default `'#3b4a6b'` */
  color?: string;
  /** CSS pixels (default 1) */
  width?: number;
  /** 0 to 1 (default 0.7) */
  opacity?: number;
  /** The lines' coordinates written along the view's west and south edges (default true) */
  labels?: boolean;
  /** The area the lines stay in, `[west, south, east, north]` in degrees (default: the CRS's area of use, Lambert-93's
   * for Lambert-93; none for another CRS, the lines then over the whole view) */
  extent?: [west: number, south: number, east: number, north: number];
  /** That area's rectangle in the CRS shaded and edged under the lines, bent as the map draws it: `true`, or its color
   * (default the grid's) and the shade's opacity (default 0.1). Nothing without an area */
  footprint?: boolean | { color?: string; opacity?: number };
}

/** A CRS grid on the map */
export interface CrsGrid {
  /** Its lines */
  readonly lines: LineLayer;
  readonly labels: SymbolLayer<CrsGridLabel> | undefined;
  /** The step drawn now, in the CRS's units */
  readonly spacing: number;
  /** The box of `extent` in the CRS, `[xmin, ymin, xmax, ymax]`, the lines kept inside it; undefined without an extent */
  readonly area: readonly [xmin: number, ymin: number, xmax: number, ymax: number] | undefined;
  /** That box shaded and its edge, when `footprint` asked for them */
  readonly footprint: { readonly shade: FillLayer; readonly edge: LineLayer } | undefined;
  remove(): void;
}

/** What the grid needs of the map */
export type CrsGridHost = Pick<GeoMap, 'getBounds' | 'metersPerPixel' | 'addLines' | 'addSymbols' | 'addFills' | 'on'>;

/** A grid label's text and where it stands of its point */
export interface CrsGridLabel {
  text: string;
  anchor: 'bottom-left' | 'left';
}

/** Lines at most along each axis: past them, the step grows tenfold */
const MAX_LINES = 40;
/** Points along each line (curved on the map) */
const STEPS = 24;
/** Points along each edge of the area's rectangle: its box measured on them, its footprint bent through them */
const EDGE_STEPS = 64;

/** A coordinate as a label: kilometres from a step of 1 km, metres under it */
const coordinate = (value: number, spacing: number) =>
  spacing >= 1000 ? `${Math.round(value / 1000).toLocaleString('fr-FR')} km` : `${value.toLocaleString('fr-FR')} m`;

/** The box `[xmin, ymin, xmax, ymax]` of points (x, y pairs), those that do not project (infinite, NaN) left out */
const boxOf = (points: Float64Array): [number, number, number, number] => {
  const pairs = Array.from({ length: points.length / 2 }, (_, i) => [points[2 * i] ?? 0, points[2 * i + 1] ?? 0]);
  const finite = pairs.filter(([x = 0, y = 0]) => Number.isFinite(x) && Number.isFinite(y));
  const xs = finite.map(([x = 0]) => x);
  const ys = finite.map(([, y = 0]) => y);

  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
};

/** A rectangle's edges walked round, `EDGE_STEPS` points each, closed: x, y pairs */
const rectangleRing = ([xmin = 0, ymin = 0, xmax = 0, ymax = 0]: readonly number[]): Float64Array => {
  const corners = [
    [xmin, ymin],
    [xmax, ymin],
    [xmax, ymax],
    [xmin, ymax],
  ];

  return new Float64Array([
    ...corners.flatMap(([x0 = 0, y0 = 0], side) => {
      const [x1 = 0, y1 = 0] = corners[(side + 1) % 4] ?? [];

      return Array.from({ length: EDGE_STEPS }, (_, i) => [
        x0 + ((x1 - x0) * i) / EDGE_STEPS,
        y0 + ((y1 - y0) * i) / EDGE_STEPS,
      ]).flat();
    }),
    xmin,
    ymin,
  ]);
};

/** Adds a CRS's grid to the map (see `GeoMap.addCrsGrid`) */
export const addCrsGrid = (map: CrsGridHost, options: CrsGridOptions = {}): CrsGrid => {
  const { color = '#3b4a6b', width = 1, opacity = 0.7, labels = true } = options;
  const { crs: name = 'EPSG:2154' } = options;
  const crs = getCrs(name);
  const lonLat = (x: number, y: number): [number, number] => {
    const [lon = 0, lat = 0] = crs.inverse([x, y]);

    return [lon, lat];
  };
  /** Longitudes and latitudes (pairs) in the CRS, in place; a point that does not project there (Web Mercator's
   * poles) taken again at the edge of the Mercator map */
  const projected = (points: Float64Array): Float64Array => {
    const lonLats = points.slice();

    forwardMany(crs, points);
    points.forEach((_, k) => {
      if (k % 2 === 1 || (Number.isFinite(points[k]) && Number.isFinite(points[k + 1]))) return;

      const lat = Math.max(-CAP_LATITUDE, Math.min(CAP_LATITUDE, lonLats[k + 1] ?? 0));
      const [x = Number.NaN, y = Number.NaN] = crs.forward([lonLats[k] ?? 0, lat]);

      points[k] = x;
      points[k + 1] = y;
    });

    return points;
  };
  const state = { spacing: 0 };
  const extent = options.extent ?? areaOfUse(name);
  // The extent's edges in the CRS: its box there, the area
  const area = extent && boxOf(projected(rectangleRing(extent)));

  /** The lines and labels of the view */
  const draw = (): { lines: Feature[]; points: Feature<CrsGridLabel>[] } => {
    const [west, south, east, north] = map.getBounds();
    // The view's corners and edges in the CRS: its box there, kept to the area
    const quarters = [0, 0.25, 0.5, 0.75, 1];
    const view = boxOf(
      projected(
        new Float64Array(
          quarters.flatMap((u) => quarters.flatMap((v) => [west + (east - west) * u, south + (north - south) * v])),
        ),
      ),
    );
    const [xmin, ymin, xmax, ymax] = area
      ? [Math.max(view[0], area[0]), Math.max(view[1], area[1]), Math.min(view[2], area[2]), Math.min(view[3], area[3])]
      : view;
    let spacing = options.spacing ?? roundLength(Math.max(1, (map.metersPerPixel() ?? 100) * 150));

    while (Math.max(xmax - xmin, ymax - ymin) / spacing > MAX_LINES) spacing *= 10;
    state.spacing = spacing;

    const ticks = (low: number, high: number) =>
      Array.from(
        { length: Math.max(0, Math.floor(high / spacing) - Math.ceil(low / spacing) + 1) },
        (_, i) => (Math.ceil(low / spacing) + i) * spacing,
      );
    const along = (fixed: number, low: number, high: number, vertical: boolean) =>
      Array.from({ length: STEPS + 1 }, (_, i) => {
        const t = low + ((high - low) * i) / STEPS;

        return vertical ? lonLat(fixed, t) : lonLat(t, fixed);
      });
    const vertical = ticks(xmin, xmax);
    const horizontal = ticks(ymin, ymax);
    const line = (coordinates: [number, number][]): Feature => ({
      type: 'Feature',
      geometry: { type: 'LineString', coordinates },
      properties: {},
    });
    const label = (at: [number, number], text: string, anchor: CrsGridLabel['anchor']): Feature<CrsGridLabel> => ({
      type: 'Feature',
      geometry: { type: 'Point', coordinates: at },
      properties: { text, anchor },
    });

    return {
      lines: [
        ...vertical.map((x) => line(along(x, ymin, ymax, true))),
        ...horizontal.map((y) => line(along(y, xmin, xmax, false))),
      ],
      points: [
        // A little inside the view's edges, their text whole
        ...vertical.map((x) => label(lonLat(x, ymin + (ymax - ymin) * 0.01), coordinate(x, spacing), 'bottom-left')),
        ...horizontal.map((y) => label(lonLat(xmin + (xmax - xmin) * 0.01, y), coordinate(y, spacing), 'left')),
      ],
    };
  };

  /** The area's rectangle shaded and edged under the lines: straight in the CRS, bent on the map */
  const addFootprint = (box: readonly number[], style: { color?: string; opacity?: number }) => {
    const ring = rectangleRing(box);

    inverseMany(crs, ring);

    const coordinates = Array.from({ length: ring.length / 2 }, (_, i): [number, number] => [
      ring[2 * i] ?? 0,
      ring[2 * i + 1] ?? 0,
    ]);
    const footprintColor = style.color ?? color;

    return {
      shade: map.addFills({
        data: [{ type: 'Feature', geometry: { type: 'Polygon', coordinates: [coordinates] }, properties: {} }],
        color: footprintColor,
        opacity: style.opacity ?? 0.1,
      }),
      edge: map.addLines({
        data: [{ type: 'Feature', geometry: { type: 'LineString', coordinates }, properties: {} }],
        color: footprintColor,
        width: width * 1.5,
        opacity,
      }),
    };
  };

  // Under the lines: added before them
  const footprint =
    area && options.footprint
      ? addFootprint(area, typeof options.footprint === 'object' ? options.footprint : {})
      : undefined;
  const first = draw();
  const lines = map.addLines({ data: first.lines, color, width, opacity });
  const labelLayer = labels
    ? map.addSymbols<CrsGridLabel>({
        data: first.points,
        text: (p) => p.text,
        size: 11,
        color,
        haloColor: '#ffffff',
        haloWidth: 1.5,
        anchor: (p) => p.anchor,
        overlap: 'allow',
      })
    : undefined;
  const off = map.on('moveend', () => {
    const next = draw();

    lines.setData(next.lines);
    labelLayer?.setData(next.points);
  });

  return {
    lines,
    labels: labelLayer,
    get spacing() {
      return state.spacing;
    },
    area,
    footprint,
    remove() {
      off();
      lines.remove();
      labelLayer?.remove();
      footprint?.shade.remove();
      footprint?.edge.remove();
    },
  };
};
