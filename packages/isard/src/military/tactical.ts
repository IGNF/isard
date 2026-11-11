/**
 * Tactical graphics (#266): the lines and areas of a plan from their symbol code and their control points. The code in
 * either form: MIL-STD-2525C's 15 letters (`GFGPGLB----KUSX`), or the numeric SIDC of MIL-STD-2525D and E, APP-6D and
 * E (20 digits, its symbol set 25: control measures, `10032500001101000000`). The graphics as GeoJSON for the map's
 * layers (`addTacticalGraphics`): boundaries with their echelon, phase lines named at both ends, axes of advance (main
 * and supporting attacks) as arrows, areas (assembly areas, objectives, areas of operations) named in their middle.
 * Colored by the identity (friend, hostile, neutral, unknown), dashed when planned. Laid out in metres east and north
 * of their first point: for a plan's scale.
 */

import type { Feature, FeatureCollection, Position } from '../layers/features.ts';
import type { LonLat } from '../types.ts';
import { RAD } from '../util/geo.ts';

/** The kinds of graphics drawn, by their function in the SIDC */
export type TacticalKind =
  | 'boundary'
  | 'phase-line'
  | 'main-attack'
  | 'supporting-attack'
  | 'assembly-area'
  | 'objective'
  | 'area';

/** The function identifiers (the SIDC's letters 5 to 10, MIL-STD-2525C) of the graphics drawn */
const FUNCTIONS: Record<string, TacticalKind> = {
  'GLB---': 'boundary',
  'GLP---': 'phase-line',
  'OLAGM-': 'main-attack',
  'OLAGS-': 'supporting-attack',
  'GAA---': 'assembly-area',
  'OAO---': 'objective',
  'GAG---': 'area',
};

/** The entities (the numeric SIDC's digits 11 to 16, symbol set 25) of the graphics drawn */
const ENTITIES: Record<string, TacticalKind> = {
  '110100': 'boundary',
  '140300': 'phase-line',
  '151403': 'main-attack',
  '151404': 'supporting-attack',
  '150200': 'assembly-area',
  '150300': 'assembly-area',
  '151700': 'objective',
  '120100': 'area',
};

/** What a graphic is drawn as: friend, hostile, neutral or unknown */
type Identity = 'friend' | 'hostile' | 'neutral' | 'unknown';

const COLORS: Record<Identity, string> = {
  friend: '#1c4f9c',
  hostile: '#d10a11',
  neutral: '#00873e',
  unknown: '#b38600',
};

/** The identities of MIL-STD-2525C's affiliations (the second letter): assumed friends as friends, suspects and
 * jokers and fakers as hostiles, the pending and the unknown as unknown */
const AFFILIATIONS: Record<string, Identity> = {
  F: 'friend',
  A: 'friend',
  D: 'friend',
  M: 'friend',
  H: 'hostile',
  S: 'hostile',
  J: 'hostile',
  K: 'hostile',
  N: 'neutral',
  L: 'neutral',
};

/** The identities of the numeric SIDC's standard identities (its fourth digit): 0 pending, 1 unknown, 2 assumed
 * friend, 3 friend, 4 neutral, 5 suspect, 6 hostile */
const IDENTITIES: Identity[] = ['unknown', 'unknown', 'friend', 'friend', 'neutral', 'hostile', 'hostile'];

/** The echelons written on a boundary, by the numeric SIDC's amplifier (its digits 9 and 10) */
const ECHELONS: Record<string, string> = {
  '11': 'Ø',
  '12': '•',
  '13': '••',
  '14': '•••',
  '15': 'I',
  '16': 'II',
  '17': 'III',
  '18': 'X',
  '21': 'XX',
  '22': 'XXX',
  '23': 'XXXX',
  '24': 'XXXXX',
  '25': 'XXXXXX',
  '26': '++',
};

/** What a SIDC says of a graphic: its kind, its identity, whether it is planned, its echelon */
interface Decoded {
  kind: TacticalKind;
  identity: Identity;
  planned: boolean;
  echelon: string | undefined;
}

/** A SIDC read, in either form; undefined for a graphic not drawn here */
const decode = (sidc: string): Decoded | undefined => {
  const code = sidc.trim().toUpperCase();

  if (/^\d{20}$/.test(code)) {
    const kind = code.slice(4, 6) === '25' ? ENTITIES[code.slice(10, 16)] : undefined;

    return kind
      ? {
          kind,
          identity: IDENTITIES[Number(code[3])] ?? 'unknown',
          // Its status: 1 planned or anticipated
          planned: code[6] === '1',
          echelon: ECHELONS[code.slice(8, 10)],
        }
      : undefined;
  }

  const kind = code[0] === 'G' ? FUNCTIONS[code.slice(4, 10)] : undefined;

  return kind
    ? {
        kind,
        identity: AFFILIATIONS[code[1] ?? ''] ?? 'unknown',
        // Its status: A anticipated or planned
        planned: code[3] === 'A',
        echelon: undefined,
      }
    : undefined;
};

/** What a graphic says beside its geometry */
export interface TacticalOptions {
  /** Its name: a phase line's (`PL BLUE`), an area's, an objective's */
  name?: string;
  /** A boundary's echelon, as written on it (`XX` for divisions, `III` for regiments; default the numeric SIDC's) */
  echelon?: string;
  /** An axis's width at its start, metres (default a tenth of its length) */
  width?: number;
}

/** The properties of a graphic's lines, areas and labels */
export interface TacticalProperties {
  kind: TacticalKind;
  sidc: string;
  color: string;
  /** Planned (the SIDC's status: `A` in letters, 1 in digits): its lines dashed */
  planned: boolean;
  /** A label's text */
  text: string;
}

/** A graphic as GeoJSON: its lines (outlines included), its areas filled (an axis of the main attack), its labels */
export interface TacticalGraphic {
  lines: FeatureCollection<TacticalProperties>;
  areas: FeatureCollection<TacticalProperties>;
  labels: FeatureCollection<TacticalProperties>;
}

/** The kind of graphic a SIDC names, if one drawn here: in letters, its scheme `G` (tactical graphics) and its
 * function; in digits, its symbol set 25 (control measures) and its entity */
export const tacticalKind = (sidc: string): TacticalKind | undefined => decode(sidc)?.kind;

/** Metres east and north of an origin, and back (a plan's scale: some tens of kilometres) */
const local = ([lon0, lat0]: Position) => {
  const k = Math.cos((lat0 ?? 0) * RAD) * 6_371_008.8 * RAD;
  const n = 6_371_008.8 * RAD;

  return {
    to: ([lon = 0, lat = 0]: Position): [number, number] => [(lon - (lon0 ?? 0)) * k, (lat - (lat0 ?? 0)) * n],
    from: ([x, y]: readonly [number, number]): Position => [(lon0 ?? 0) + x / k, (lat0 ?? 0) + y / n],
  };
};

/** The unit direction from `a` to `b` */
const unit = (a: readonly [number, number], b: readonly [number, number]): [number, number] => {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const l = Math.hypot(dx, dy) || 1;

  return [dx / l, dy / l];
};

/** An axis of advance as an arrow along its points: its body narrowing from `width` to two thirds of it, its head at
 * the last point twice as wide as the body there and as long */
const arrow = (points: Position[], width?: number): Position[] => {
  const [first] = points;

  if (!first || points.length < 2) return [];

  const { to, from } = local(first);
  const xy = points.map(to);
  const length = xy
    .slice(1)
    .reduce((sum, p, i) => sum + Math.hypot(p[0] - (xy[i]?.[0] ?? 0), p[1] - (xy[i]?.[1] ?? 0)), 0);
  const start = width ?? length / 10;
  const end = (start * 2) / 3;
  const head = Math.min(end * 1.5, length / 3);
  // The body ends `head` before the tip, along the last stretch
  const tip = xy.at(-1) ?? [0, 0];
  const last = unit(xy.at(-2) ?? tip, tip);
  const neck: [number, number] = [tip[0] - last[0] * head, tip[1] - last[1] * head];
  const body = [...xy.slice(0, -1), neck];
  let along = 0;
  // Half widths along the body, its sides offset (mitered at its bends)
  const sides = body.map((p, i) => {
    if (i > 0) along += Math.hypot(p[0] - (body[i - 1]?.[0] ?? 0), p[1] - (body[i - 1]?.[1] ?? 0));

    const half = (start + (end - start) * Math.min(along / Math.max(length - head, 1), 1)) / 2;
    const before = unit(body[Math.max(i - 1, 0)] ?? p, body[i === 0 ? 1 : i] ?? p);
    const after = unit(body[i === body.length - 1 ? i - 1 : i] ?? p, body[Math.min(i + 1, body.length - 1)] ?? p);
    const [nx, ny] = [-(before[1] + after[1]), before[0] + after[0]];
    const n = Math.hypot(nx, ny) || 1;
    const cos = (nx * -before[1] + ny * before[0]) / n;
    const miter = half / Math.max(Math.abs(cos), 0.5);

    return [
      [p[0] + (nx * miter) / n, p[1] + (ny * miter) / n],
      [p[0] - (nx * miter) / n, p[1] - (ny * miter) / n],
    ] as const;
  });
  const [lx, ly] = [-last[1], last[0]];
  const ring: [number, number][] = [
    ...sides.map(([left]) => [left[0], left[1]] as [number, number]),
    [neck[0] + lx * end, neck[1] + ly * end],
    [tip[0], tip[1]],
    [neck[0] - lx * end, neck[1] - ly * end],
    ...sides.reverse().map(([, right]) => [right[0], right[1]] as [number, number]),
  ];

  return [...ring, ring[0] ?? [0, 0]].map(from);
};

/** The point halfway along a line */
const middle = (points: Position[]): Position => {
  const lengths = points
    .slice(1)
    .map((p, i) => Math.hypot((p[0] ?? 0) - (points[i]?.[0] ?? 0), (p[1] ?? 0) - (points[i]?.[1] ?? 0)));
  const half = lengths.reduce((a, b) => a + b, 0) / 2;
  let walked = 0;

  for (const [i, l] of lengths.entries()) {
    const a = points[i] ?? [0, 0];
    const b = points[i + 1] ?? a;

    if (walked + l >= half) {
      const t = l > 0 ? (half - walked) / l : 0;

      return [(a[0] ?? 0) + ((b[0] ?? 0) - (a[0] ?? 0)) * t, (a[1] ?? 0) + ((b[1] ?? 0) - (a[1] ?? 0)) * t];
    }
    walked += l;
  }

  return points[0] ?? [0, 0];
};

/** The middle of a ring's points */
const centroid = (ring: Position[]): Position => {
  const points = ring.slice(0, -1);
  const n = Math.max(points.length, 1);

  return [points.reduce((s, p) => s + (p[0] ?? 0), 0) / n, points.reduce((s, p) => s + (p[1] ?? 0), 0) / n];
};

const collection = (features: Feature<TacticalProperties>[]): FeatureCollection<TacticalProperties> => ({
  type: 'FeatureCollection',
  features,
});

/**
 * A tactical graphic from its SIDC (`GFGPGLB--------` in letters, `10032500001101000000` in digits) and its control points
 * (longitude, latitude): a line's points in order, an axis's from its start to its tip, an area's ring. Undefined for
 * a SIDC not drawn here (see `tacticalKind`)
 */
export const tacticalGraphic = (
  sidc: string,
  points: readonly (LonLat | Position)[],
  options: TacticalOptions = {},
): TacticalGraphic | undefined => {
  const decoded = decode(sidc);

  if (!decoded || points.length < 2) return undefined;

  const { kind } = decoded;
  const echelon = options.echelon ?? decoded.echelon;
  const coordinates = points.map((p): Position => [p[0], p[1]]);
  const base = { kind, sidc, color: COLORS[decoded.identity], planned: decoded.planned, text: '' };
  const name = options.name ?? '';
  const line = (c: Position[]): Feature<TacticalProperties> => ({
    type: 'Feature',
    geometry: { type: 'LineString', coordinates: c },
    properties: base,
  });
  const label = (at: Position, text: string): Feature<TacticalProperties> => ({
    type: 'Feature',
    geometry: { type: 'Point', coordinates: at },
    properties: { ...base, text },
  });
  const ends = (text: string) => [label(coordinates[0] ?? [0, 0], text), label(coordinates.at(-1) ?? [0, 0], text)];

  switch (kind) {
    case 'boundary':
      return {
        lines: collection([line(coordinates)]),
        areas: collection([]),
        labels: collection(echelon ? [label(middle(coordinates), echelon)] : []),
      };
    case 'phase-line':
      return {
        lines: collection([line(coordinates)]),
        areas: collection([]),
        labels: collection(ends(`PL ${name}`.trim())),
      };
    case 'main-attack':
    case 'supporting-attack': {
      const ring = arrow(coordinates, options.width);
      const polygon: Feature<TacticalProperties> = {
        type: 'Feature',
        geometry: { type: 'Polygon', coordinates: [ring] },
        properties: base,
      };

      return {
        lines: collection([line(ring)]),
        // The main attack's arrow filled, the supporting attack's outlined
        areas: collection(kind === 'main-attack' ? [polygon] : []),
        labels: collection(name ? [label(middle(coordinates), name)] : []),
      };
    }
    default: {
      const first = coordinates[0] ?? [0, 0];
      const ring = [...coordinates, ...(coordinates.at(-1)?.join() === first.join() ? [] : [first])];
      const prefix = { 'assembly-area': 'AA', objective: 'OBJ', area: '' }[kind];

      return {
        lines: collection([line(ring)]),
        areas: collection([]),
        labels: collection([label(centroid(ring), `${prefix} ${name}`.trim())]),
      };
    }
  }
};

/** Several graphics as one: their lines, areas and labels together */
export const mergeTactical = (graphics: readonly (TacticalGraphic | undefined)[]): TacticalGraphic => {
  const all = graphics.filter((g): g is TacticalGraphic => g !== undefined);

  return {
    lines: collection(all.flatMap((g) => g.lines.features)),
    areas: collection(all.flatMap((g) => g.areas.features)),
    labels: collection(all.flatMap((g) => g.labels.features)),
  };
};
