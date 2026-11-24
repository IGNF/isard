/**
 * The MGRS grid over the map (`GeoMap.addMgrsGrid`, #263), as its squares are talked about: far out the UTM zones and
 * latitude bands (`31U`), then each zone's 100 km squares (`DQ`), then their 10 km and 1 km lines, labelled with their
 * kilometres within the square as a military map reads them. Each zone's lines are its own projection's straight
 * lines, cut at its edges; made again as the camera stops. The standard 6° zones (Norway's and Svalbard's exceptions
 * drawn as the others).
 */

import type { LineLayer } from '../data/features.api.ts';
import type { Feature } from '../data/features.ts';
import { getCrs } from '../geodesy/crs.ts';
import { latitudeBand, squareId } from '../geodesy/mgrs.ts';
import type { GeoMap } from '../map.ts';
import type { LonLat } from '../types.ts';
import type { SymbolLayer } from './symbols.ts';

export interface MgrsGridOptions {
  /** Default `'#7a2f2f'` */
  color?: string;
  /** CSS pixels (default 1) */
  width?: number;
  /** 0 to 1 (default 0.8) */
  opacity?: number;
  /** The zones', squares' and lines' names (default true) */
  labels?: boolean;
}

/** An MGRS grid on the map */
export interface MgrsGrid {
  readonly lines: LineLayer;
  readonly labels: SymbolLayer<MgrsGridLabel> | undefined;
  /** The step drawn now: metres between lines, 0 for the zones alone */
  readonly spacing: number;
  remove(): void;
}

/** A label of the grid: its text, larger for a zone's or a square's name than for a line's kilometres */
export interface MgrsGridLabel {
  text: string;
  name: boolean;
}

/** What the grid needs of the map */
export type MgrsGridHost = Pick<GeoMap, 'getBounds' | 'metersPerPixel' | 'addLines' | 'addSymbols' | 'on'>;

/** Points along each line (curved on the map) */
const STEPS = 24;
/** Lines of a zone at most along each axis: past them, the next coarser step */
const MAX_LINES = 30;

/** The step of the view: the zones alone far out, then 100 km, 10 km, 1 km (a line some 120 CSS pixels apart at
 * least) */
const stepOf = (metresPerPixel: number): number =>
  [1000, 10_000, 100_000].find((step) => step / metresPerPixel >= 120) ?? (metresPerPixel > 3000 ? 0 : 100_000);

/** Adds the MGRS grid to the map (see `GeoMap.addMgrsGrid`) */
export const addMgrsGrid = (map: MgrsGridHost, options: MgrsGridOptions = {}): MgrsGrid => {
  const { color = '#7a2f2f', width = 1, opacity = 0.8, labels = true } = options;
  const state = { spacing: 0 };
  const line = (coordinates: LonLat[]): Feature => ({
    type: 'Feature',
    geometry: { type: 'LineString', coordinates },
    properties: {},
  });
  const label = (at: LonLat, text: string, name = false): Feature<MgrsGridLabel> => ({
    type: 'Feature',
    geometry: { type: 'Point', coordinates: at },
    properties: { text, name },
  });

  /** The lines and labels of the view */
  const draw = (): { lines: Feature[]; points: Feature<MgrsGridLabel>[] } => {
    const [west, south, east, north] = map.getBounds();
    const [s, n] = [Math.max(south, -80), Math.min(north, 84)];
    const spacing = stepOf(map.metersPerPixel() ?? 1000);
    const zones = Array.from(
      { length: Math.min(60, Math.floor((east + 180) / 6) - Math.floor((west + 180) / 6) + 1) },
      (_, i) => ((Math.floor((west + 180) / 6) + i) % 60) + 1,
    );
    const lines: Feature[] = [];
    const points: Feature<MgrsGridLabel>[] = [];

    state.spacing = spacing;
    if (s >= n) return { lines, points };

    // The zones' meridians in view and the bands' parallels
    Array.from(
      { length: Math.floor((east + 180) / 6) - Math.ceil((west + 180) / 6) + 1 },
      (_, i) => (Math.ceil((west + 180) / 6) + i) * 6 - 180,
    ).forEach((lon) => {
      lines.push(line(Array.from({ length: STEPS + 1 }, (_, i) => [lon, s + ((n - s) * i) / STEPS] as LonLat)));
    });
    for (let lat = -80; lat <= 72; lat += 8) {
      if (lat >= s && lat <= n)
        lines.push(
          line([
            [west, lat],
            [(west + east) / 2, lat],
            [east, lat],
          ]),
        );
    }
    if (spacing === 0) {
      // Far out: each zone and band named at its middle in view
      zones.forEach((zone) => {
        for (let lat = -80; lat < 84; lat += 8) {
          const [low, high] = [Math.max(lat, s), Math.min(lat === 72 ? 84 : lat + 8, n)];
          // The middle of its part in view
          const lon = (Math.max(zone * 6 - 186, west) + Math.min(zone * 6 - 180, east)) / 2;

          if (low < high) {
            points.push(label([lon, (low + high) / 2], `${zone}${latitudeBand((low + high) / 2)}`, true));
          }
        }
      });

      return { lines, points };
    }

    // Each zone's lines every `spacing` metres, cut at its edges
    zones.forEach((zone) => {
      const [zoneWest, zoneEast] = [Math.max(zone * 6 - 186, west), Math.min(zone * 6 - 180, east)];

      if (zoneWest >= zoneEast) return;

      const hemisphere = s < 0 && n <= 0 ? 'S' : 'N';
      const crs = getCrs(`EPSG:${(hemisphere === 'N' ? 32600 : 32700) + zone}`);
      const corners = [0, 0.5, 1].flatMap((u) =>
        [0, 0.5, 1].map((v) => crs.forward([zoneWest + (zoneEast - zoneWest) * u, s + (n - s) * v])),
      );
      const [xs, ys] = [corners.map((p) => p[0] ?? 0), corners.map((p) => p[1] ?? 0)];
      const [xmin, xmax, ymin, ymax] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];

      if (Math.max(xmax - xmin, ymax - ymin) / spacing > MAX_LINES * 4) return;

      const ticks = (low: number, high: number) =>
        Array.from(
          { length: Math.max(0, Math.floor(high / spacing) - Math.ceil(low / spacing) + 1) },
          (_, i) => (Math.ceil(low / spacing) + i) * spacing,
        );
      const inZone = ([lon]: LonLat) => lon >= zone * 6 - 186 - 1e-9 && lon <= zone * 6 - 180 + 1e-9;
      // A line of the zone's projection, its pieces within the zone
      const cut = (point: (t: number) => LonLat) => {
        const pieces: LonLat[][] = [[]];

        for (let i = 0; i <= STEPS; i += 1) {
          const p = point(i / STEPS);

          if (inZone(p)) pieces.at(-1)?.push(p);
          else if ((pieces.at(-1)?.length ?? 0) > 0) pieces.push([]);
        }
        lines.push(...pieces.filter((piece) => piece.length > 1).map(line));
      };
      const lonLat = (x: number, y: number): LonLat => {
        const [lon = 0, lat = 0] = crs.inverse([x, y]);

        return [lon, lat];
      };
      const kilometres = (value: number) => String(Math.round((value % 100_000) / 1000)).padStart(2, '0');

      ticks(xmin, xmax).forEach((x) => {
        cut((t) => lonLat(x, ymin + (ymax - ymin) * t));
        if (spacing < 100_000) points.push(label(lonLat(x, ymin + (ymax - ymin) * 0.02), kilometres(x)));
      });
      ticks(ymin, ymax).forEach((y) => {
        cut((t) => lonLat(xmin + (xmax - xmin) * t, y));
        if (spacing < 100_000) {
          const at = lonLat(xmin + (xmax - xmin) * 0.02, y);

          if (inZone(at)) points.push(label(at, kilometres(y)));
        }
      });
      // The 100 km squares named at the middle of their part in view, a sliver of one left unnamed
      if (spacing === 100_000) {
        ticks(xmin - 100_000, xmax).forEach((x) => {
          ticks(ymin - 100_000, ymax).forEach((y) => {
            const [left, right] = [Math.max(x, xmin), Math.min(x + 100_000, xmax)];
            const [bottom, top] = [Math.max(y, ymin), Math.min(y + 100_000, ymax)];
            const middle = lonLat((left + right) / 2, (bottom + top) / 2);
            const seen = Math.min(right - left, top - bottom) > 15_000;

            if (seen && inZone(middle) && middle[0] > west && middle[0] < east && middle[1] > s && middle[1] < n) {
              points.push(label(middle, squareId({ zone, easting: x + 50_000, northing: y + 50_000 }), true));
            }
          });
        });
      }
    });

    return { lines, points };
  };

  const first = draw();
  const lines = map.addLines({ data: first.lines, color, width, opacity });
  const labelLayer = labels
    ? map.addSymbols<MgrsGridLabel>({
        data: first.points,
        text: (p) => p.text,
        size: (p) => (p.name ? 18 : 12),
        color,
        haloColor: '#ffffff',
        haloWidth: 1.5,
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
