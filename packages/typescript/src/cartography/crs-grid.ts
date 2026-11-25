/**
 * The grid of a projected CRS over the map (`GeoMap.addCrsGrid`): Lambert-93's kilometric grid by default, its lines
 * every round step of the CRS's metres (1, 2 or 5 times a power of ten, fitted to the zoom), labelled with their
 * coordinate, made again as the camera stops. The lines are the CRS's straight lines, curved on the Mercator map.
 */

import type { LineLayer } from '../data/features.api.ts';
import type { Feature } from '../data/features.ts';
import { type CrsLike, forwardMany, getCrs } from '../geodesy/crs.ts';
import type { GeoMap } from '../map.ts';
import { roundLength } from '../ui/scale.ts';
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
}

/** A CRS grid on the map */
export interface CrsGrid {
  /** Its lines */
  readonly lines: LineLayer;
  readonly labels: SymbolLayer<CrsGridLabel> | undefined;
  /** The step drawn now, in the CRS's units */
  readonly spacing: number;
  remove(): void;
}

/** What the grid needs of the map */
export type CrsGridHost = Pick<GeoMap, 'getBounds' | 'metersPerPixel' | 'addLines' | 'addSymbols' | 'on'>;

/** A grid label's text and where it stands of its point */
export interface CrsGridLabel {
  text: string;
  anchor: 'bottom-left' | 'left';
}

/** Lines at most along each axis: past them, the step grows tenfold */
const MAX_LINES = 40;
/** Points along each line (curved on the map) */
const STEPS = 24;

/** A coordinate as a label: kilometres from a step of 1 km, metres under it */
const coordinate = (value: number, spacing: number) =>
  spacing >= 1000 ? `${Math.round(value / 1000).toLocaleString('fr-FR')} km` : `${value.toLocaleString('fr-FR')} m`;

/** Adds a CRS's grid to the map (see `GeoMap.addCrsGrid`) */
export const addCrsGrid = (map: CrsGridHost, options: CrsGridOptions = {}): CrsGrid => {
  const { color = '#3b4a6b', width = 1, opacity = 0.7, labels = true } = options;
  const crs = getCrs(options.crs ?? 'EPSG:2154');
  const lonLat = (x: number, y: number): [number, number] => {
    const [lon = 0, lat = 0] = crs.inverse([x, y]);

    return [lon, lat];
  };
  const state = { spacing: 0 };

  /** The lines and labels of the view */
  const draw = (): { lines: Feature[]; points: Feature<CrsGridLabel>[] } => {
    const [west, south, east, north] = map.getBounds();
    // The view's corners and edges in the CRS: its box there
    const quarters = [0, 0.25, 0.5, 0.75, 1];
    const samples = new Float64Array(
      quarters.flatMap((u) => quarters.flatMap((v) => [west + (east - west) * u, south + (north - south) * v])),
    );

    forwardMany(crs, samples);

    const xs = samples.filter((_, k) => k % 2 === 0);
    const ys = samples.filter((_, k) => k % 2 === 1);
    const [xmin, xmax, ymin, ymax] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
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
    remove() {
      off();
      lines.remove();
      labelLayer?.remove();
    },
  };
};
