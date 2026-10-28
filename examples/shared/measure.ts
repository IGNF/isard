/** The measure example's figures: the points picked on what is drawn (a roof, a mesh, the relief) and, by mode, the
 * lengths between them (along the ground and in space), the area they close (on the ground and in space: a sloping
 * roof's own) or each one's height above the ground */

import type { FeatureCollection, LonLat } from 'isard';
import { metres } from './profile.ts';

/** What the points measure: a line's lengths, a polygon's area, or each point's height above the ground */
export type MeasureMode = 'distance' | 'area' | 'height';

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

/** Metres in a degree of latitude, on the sphere `metres` measures on */
const DEGREE = metres([0, 0], [0, 1]);

/** The points in metres around the first one: east, north, up (its altitude), on the plane tangent there */
const local = (points: readonly MeasuredPoint[]): [number, number, number][] => {
  const [lon0 = 0, lat0 = 0] = points[0]?.lonLat ?? [];
  const east = DEGREE * Math.cos((lat0 * Math.PI) / 180);

  return points.map(({ lonLat: [lon, lat], altitude }) => [(lon - lon0) * east, (lat - lat0) * DEGREE, altitude]);
};

/** A polygon's area, m²: on the ground (as a map shows it) and in space (Newell's: a sloping roof's own surface, the
 * points on one plane or nearly); its perimeter in space; none under three points */
export const area = (points: readonly MeasuredPoint[]): { ground: number; space: number; perimeter: number } => {
  if (points.length < 3) return { ground: 0, space: 0, perimeter: 0 };

  const p = local(points);
  const next = (i: number) => p[(i + 1) % p.length] ?? [0, 0, 0];
  // The sums of the cross products of the edges: the normal's components, twice the area projected on each plane
  const [nx, ny, nz] = p.reduce(
    ([x, y, z], [ax, ay, az], i) => {
      const [bx, by, bz] = next(i);

      return [x + (ay - by) * (az + bz), y + (az - bz) * (ax + bx), z + (ax - bx) * (ay + by)];
    },
    [0, 0, 0],
  );
  const closed = [...points, points[0] ?? points[points.length - 1]].filter((q): q is MeasuredPoint => q !== undefined);

  return { ground: Math.abs(nz) / 2, space: Math.hypot(nx, ny, nz) / 2, perimeter: totals(closed).length };
};

/** Square metres to the square metre, hectares past 1 ha */
export const areaText = (m2: number): string =>
  m2 >= 10_000 ? `${(m2 / 10_000).toFixed(2)} ha` : `${Math.round(m2).toLocaleString('en-GB')} m²`;

/** Metres to the decimetre, kilometres past 1 km */
export const measureText = (m: number): string =>
  Math.abs(m) >= 1000 ? `${(m / 1000).toFixed(2)} km` : `${m.toFixed(1)} m`;

/** What the panel says by mode: nothing yet, a point's altitude, the whole line, the area, the last height */
export const figuresText = (points: readonly MeasuredPoint[], mode: MeasureMode = 'distance'): string => {
  const [first] = points;
  const last = points.at(-1);

  if (!first || !last) return 'No point yet';
  if (mode === 'height') {
    return `${measureText(last.height)} above the ground (altitude ${measureText(last.altitude)})`;
  }
  if (mode === 'area') {
    if (points.length < 3) return `${points.length} point${points.length > 1 ? 's' : ''}: three at least for an area`;

    const a = area(points);

    return `${areaText(a.space)} in space · ${areaText(a.ground)} on the ground · perimeter ${measureText(a.perimeter)}`;
  }
  if (points.length === 1) {
    return `Altitude ${measureText(first.altitude)} (${measureText(first.height)} above the ground)`;
  }

  const { length, ground, rise } = totals(points);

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
  mode: MeasureMode = 'distance',
): void => {
  const screen = points.map((p) => project(p.lonLat, p.height));
  const title = overlay.querySelector('title');
  const text = (at: [number, number], content: string) => {
    const label = svgElement('text', { x: at[0], y: at[1] });

    label.textContent = content;
    overlay.append(label);
  };

  overlay.replaceChildren(...(title ? [title] : []));
  if (mode === 'height') {
    // Each point's height at the middle of its line down to the ground
    points.forEach((p, i) => {
      const [top, foot] = [screen[i], project(p.lonLat, 0)];

      if (top && foot) text([(top[0] + foot[0]) / 2 + 8, (top[1] + foot[1]) / 2], `↕ ${measureText(p.height)}`);
    });
  }

  // The area at the middle of its points
  const shown = screen.filter((s): s is [number, number] => s !== undefined);

  if (mode === 'area' && points.length >= 3 && shown.length > 0) {
    const sum = shown.reduce(([x, y], [sx, sy]) => [x + sx, y + sy], [0, 0]);

    // Under the middle, clear of a side's label there
    text([sum[0] / shown.length, sum[1] / shown.length + 18], areaText(area(points).space));
  }

  // The segments' lengths, the area's closing one too
  const closing = mode === 'area' && points.length >= 3 && points[0] ? [points[0]] : [];
  const ring = mode === 'height' ? [] : [...points, ...closing];
  const ringScreen = [...screen, ...(closing.length > 0 ? [screen[0]] : [])];

  segments(ring).forEach((s, i) => {
    const [a, b] = [ringScreen[i], ringScreen[i + 1]];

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

/** A line in space through points, each at its height above the relief (`altitudeReference: 'ground'`) */
const lineOf = (points: readonly { lonLat: LonLat; height: number }[]): FeatureCollection['features'][number] => ({
  type: 'Feature',
  properties: {},
  geometry: { type: 'LineString', coordinates: points.map(({ lonLat, height }) => [...lonLat, height]) },
});

/** What is drawn of the points by mode: the line through them (none under two points), the polygon closed (from three),
 * or each point's line down to the ground */
export const pathOf = (points: readonly MeasuredPoint[], mode: MeasureMode = 'distance'): FeatureCollection => {
  const [first] = points;

  if (mode === 'height') {
    return {
      type: 'FeatureCollection',
      features: points.map((p) => lineOf([p, { lonLat: p.lonLat, height: 0 }])),
    };
  }

  const ring = mode === 'area' && points.length >= 3 && first ? [...points, first] : points;

  return { type: 'FeatureCollection', features: ring.length > 1 ? [lineOf(ring)] : [] };
};
