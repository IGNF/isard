/** The measure example's figures: the points picked on what is drawn (a roof, a mesh, the relief) and the lengths
 * between them, along the ground and in space */

import type { LonLat } from 'isard';
import { metres } from './profile.ts';

/** A point picked: where, its height above the relief (to draw it there) and its altitude above the sea */
export interface MeasuredPoint {
  lonLat: LonLat;
  height: number;
  altitude: number;
}

/** A segment's lengths, metres: along the ground, up (or down: negative) and in space */
export interface Segment {
  ground: number;
  rise: number;
  length: number;
}

const segment = (a: MeasuredPoint, b: MeasuredPoint): Segment => {
  const ground = metres(a.lonLat, b.lonLat);
  const rise = b.altitude - a.altitude;

  return { ground, rise, length: Math.hypot(ground, rise) };
};

/** The segments between the points, in order */
export const segments = (points: readonly MeasuredPoint[]): Segment[] =>
  points.slice(0, -1).map((a, i) => segment(a, points[i + 1] ?? a));

/** The whole line: its length in space and along the ground, and the rise from its first point to its last */
export const totals = (points: readonly MeasuredPoint[]): Segment => {
  const all = segments(points);

  return {
    ground: all.reduce((sum, s) => sum + s.ground, 0),
    rise: (points.at(-1)?.altitude ?? 0) - (points[0]?.altitude ?? 0),
    length: all.reduce((sum, s) => sum + s.length, 0),
  };
};

/** Metres to the decimetre, kilometres past 1 km */
export const measureText = (m: number): string =>
  Math.abs(m) >= 1000 ? `${(m / 1000).toFixed(2)} km` : `${m.toFixed(1)} m`;
