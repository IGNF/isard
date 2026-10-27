/** The measure example's figures: the points picked on what is drawn (a roof, a mesh, the relief) and the lengths
 * between them, along the ground and in space */

import type { FeatureCollection, LonLat } from 'isard';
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

/** What the panel says: nothing yet, a point's altitude, or the whole line */
export const figuresText = (points: readonly MeasuredPoint[]): string => {
  const [first] = points;
  const { length, ground, rise } = totals(points);

  if (!first) return 'No point yet';
  if (points.length === 1) {
    return `Altitude ${measureText(first.altitude)} (${measureText(first.height)} above the ground)`;
  }

  return `${measureText(length)} in space · ${measureText(ground)} along the ground · ↕ ${measureText(rise)} from the first point`;
};

/** An SVG element with its attributes */
const svgElement = <K extends keyof SVGElementTagNameMap>(tag: K, attributes: Record<string, string | number>) => {
  const created = document.createElementNS('http://www.w3.org/2000/svg', tag);

  Object.entries(attributes).forEach(([name, value]) => {
    created.setAttribute(name, String(value));
  });

  return created;
};

/**
 * The labels of the measured line where the camera now shows it, in `overlay` (an SVG over the map, its `<title>`
 * kept): its points, each segment's length in space and rise at its middle. `project`: a point's place on screen at
 * its height (`map.project`), undefined behind the camera
 */
export const drawLabels = (
  overlay: SVGSVGElement,
  points: readonly MeasuredPoint[],
  project: (lonLat: LonLat, height: number) => [x: number, y: number] | undefined,
): void => {
  const screen = points.map((p) => project(p.lonLat, p.height));
  const title = overlay.querySelector('title');

  overlay.replaceChildren(...(title ? [title] : []));
  segments(points).forEach((s, i) => {
    const [a, b] = [screen[i], screen[i + 1]];

    if (!a || !b) return;

    const label = svgElement('text', { x: (a[0] + b[0]) / 2, y: (a[1] + b[1]) / 2 - 6 });

    label.textContent =
      Math.abs(s.rise) >= 0.5 ? `${measureText(s.length)} · ↕ ${measureText(s.rise)}` : measureText(s.length);
    overlay.append(label);
  });
  screen.forEach((s) => {
    if (s) overlay.append(svgElement('circle', { cx: s[0], cy: s[1], r: 5 }));
  });
};

/** The measured line from its points, each at its height above the relief (`altitudeReference: 'ground'`); none under
 * two points */
export const pathOf = (points: readonly MeasuredPoint[]): FeatureCollection => ({
  type: 'FeatureCollection',
  features:
    points.length > 1
      ? [
          {
            type: 'Feature',
            properties: {},
            geometry: { type: 'LineString', coordinates: points.map(({ lonLat, height }) => [...lonLat, height]) },
          },
        ]
      : [],
});
