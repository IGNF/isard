/**
 * Elevation profile, shared by the TypeScript and React examples: the relief sampled along a line between two points
 * (`map.altitudeAboveSea`, from the relief tiles the map holds: as fine as those loaded there), what it climbs and
 * descends, and the chart of it as SVG paths.
 */
import type { LonLat } from 'isard';

/** The line's ends at first: Chamonix's church and the Aiguille du Midi's summit */
export const START: LonLat = [6.8694, 45.9237];
export const END: LonLat = [6.8874, 45.8786];

/** A point of the profile: where, how far along the line (metres), its altitude above the sea (metres) */
export interface ProfilePoint {
  lonLat: LonLat;
  distance: number;
  elevation: number;
}

const RADIUS = 6371008.8;
const radians = (d: number) => (d * Math.PI) / 180;

/** Metres between two points on the ground (haversine) */
export const metres = ([lon1, lat1]: LonLat, [lon2, lat2]: LonLat): number => {
  const a =
    Math.sin(radians(lat2 - lat1) / 2) ** 2 +
    Math.cos(radians(lat1)) * Math.cos(radians(lat2)) * Math.sin(radians(lon2 - lon1) / 2) ** 2;

  return 2 * RADIUS * Math.asin(Math.sqrt(a));
};

/** `count` points evenly along the line from `a` to `b`, with the relief's altitude there (those where none is loaded
 * yet left out) */
export const sample = (
  a: LonLat,
  b: LonLat,
  altitudeAt: (lonLat: LonLat) => number | undefined,
  count = 240,
): ProfilePoint[] => {
  const length = metres(a, b);

  return Array.from({ length: count }, (_, i) => {
    const t = i / (count - 1);
    const lonLat: LonLat = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];

    return { lonLat, distance: length * t, elevation: altitudeAt(lonLat) };
  }).filter((p): p is ProfilePoint => p.elevation !== undefined);
};

/** The line's length, its lowest and highest points, what it climbs and descends from `a` to `b` (metres) */
export const summary = (points: readonly ProfilePoint[]) => {
  const elevations = points.map((p) => p.elevation);
  const steps = points.slice(1).map((p, i) => p.elevation - (points[i]?.elevation ?? p.elevation));

  return {
    length: points.at(-1)?.distance ?? 0,
    lowest: Math.min(...elevations),
    highest: Math.max(...elevations),
    climb: steps.filter((d) => d > 0).reduce((a, d) => a + d, 0),
    descent: -steps.filter((d) => d < 0).reduce((a, d) => a + d, 0),
  };
};

/** The chart's size (SVG units) */
export const CHART = { width: 300, height: 110, margin: 4 };

/** The profile as SVG paths (its line, and the area under it), and where a distance falls on the chart */
export const chart = (points: readonly ProfilePoint[]) => {
  const { width, height, margin } = CHART;
  const { length, lowest, highest } = summary(points);
  const span = Math.max(highest - lowest, 1);
  const x = (distance: number) => margin + (distance / Math.max(length, 1)) * (width - 2 * margin);
  const y = (elevation: number) => height - margin - ((elevation - lowest) / span) * (height - 2 * margin);
  const line = points
    .map((p, i) => `${i ? 'L' : 'M'}${x(p.distance).toFixed(1)},${y(p.elevation).toFixed(1)}`)
    .join('');
  const area = points.length ? `${line}L${x(length).toFixed(1)},${height}L${x(0).toFixed(1)},${height}Z` : '';

  return { line, area, x, y };
};

/** The point of the profile nearest to a fraction (0 to 1) of the chart's width */
export const pointAt = (points: readonly ProfilePoint[], fraction: number): ProfilePoint | undefined => {
  const length = points.at(-1)?.distance ?? 0;
  const target = Math.min(1, Math.max(0, fraction)) * length;

  return points.reduce<ProfilePoint | undefined>(
    (best, p) => (!best || Math.abs(p.distance - target) < Math.abs(best.distance - target) ? p : best),
    undefined,
  );
};

/** Metres in words: "850 m", "4.2 km" */
export const lengthText = (m: number): string => (m >= 1000 ? `${(m / 1000).toFixed(1)} km` : `${Math.round(m)} m`);
