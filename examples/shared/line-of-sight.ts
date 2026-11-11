/** Lines of sight from the Aiguille du Midi: where it looks, the points it looks at named on the map, what each
 * measured as a sentence and as the profile of the relief under it */
import type { FeatureCollection, LineOfSightResult, SightPoint, SymbolOptions, TerrainOptions } from 'isard';

/** The relief: the IGN's (France) over the worldwide Terrain Tiles, Italy beyond the massif not flat */
export const TERRAIN = { sources: [{ model: 'terrain-tiles' }, { model: 'ign' }] } satisfies TerrainOptions;

/** Sentinel-2 in true colors (8 August 2025) under the IGN's orthophotos: both sides of the border imaged */
export const SENTINEL = {
  url: 'https://sentinel-cogs.s3.us-west-2.amazonaws.com/sentinel-s2-l2a-cogs/31/T/GL/2025/8/S2A_31TGL_20250808_0_L2A/TCI.tif',
  attribution: 'Copernicus Sentinel-2 data 2025 (ESA)',
};

/** The camera: the massif from the north-east, over the valley of Chamonix */
export const CAMERA = { center: [6.885, 45.885] as [number, number], zoom: 12.2, pitch: 62, bearing: 200 };

/** The Aiguille du Midi's terrace, 2 m up */
export const FROM: SightPoint = [6.88745, 45.87855, 2];

/** The points it looks at, on the ground: the valley, the summits round it, Italy past the massif */
export const TARGETS: [name: string, to: SightPoint][] = [
  ['Chamonix, its church', [6.8694, 45.9237, 0]],
  ['Le Brévent', [6.8378, 45.9339, 0]],
  ['The Mont Blanc', [6.8652, 45.8326, 0]],
  ['Courmayeur', [6.9725, 45.7965, 0]],
];

/** A line of sight as a sentence: seen, or what stops it and where */
export const describe = (name: string, result: LineOfSightResult): string => {
  const km = (m: number) => `${(m / 1000).toFixed(1)} km`;
  const { obstacle } = result;

  return obstacle
    ? `${name}: hidden, the line stopped ${km(obstacle.distance)} on (${km(result.distance)})`
    : `${name}: seen, ${km(result.distance)} away`;
};

/** The terrace and the points it looks at, named on the map */
export const NAMES: SymbolOptions = {
  data: {
    type: 'FeatureCollection',
    features: [['Aiguille du Midi', FROM] as const, ...TARGETS].map(([name, [lon, lat]]) => ({
      type: 'Feature',
      geometry: { type: 'Point', coordinates: [lon, lat] },
      properties: { name },
    })),
  } satisfies FeatureCollection,
  text: (p) => String(p.name ?? ''),
  size: 13,
  color: '#1b1b1b',
  haloColor: '#fff',
  haloWidth: 2,
  overlap: true,
  // Over the point, the line ending under its name
  anchor: 'bottom',
  offset: [0, -0.4],
};

/** The profile drawn: its size (SVG units), the ground's outline and area, the line seen and past the obstacle, the
 * obstacle */
export interface Profile {
  width: number;
  height: number;
  ground: string;
  area: string;
  seen: string;
  hidden: string;
  obstacle?: [x: number, y: number];
}

/** The relief under a line and the line itself, from the terrace (left) to the point (right), in SVG paths */
export const profileOf = (result: LineOfSightResult, width = 300, height = 110): Profile => {
  const { profile, distance, obstacle } = result;
  const altitudes = profile.flatMap((p) => [p.line, ...(p.ground === undefined ? [] : [p.ground])]);
  const [low, high] = [Math.min(...altitudes), Math.max(...altitudes)];
  const x = (d: number) => (distance > 0 ? (d / distance) * width : 0);
  const y = (a: number) => height - 4 - ((a - low) / Math.max(high - low, 1)) * (height - 8);
  const path = (points: [number, number][]) =>
    points.map(([px, py], i) => `${i === 0 ? 'M' : 'L'}${px.toFixed(1)},${py.toFixed(1)}`).join('');
  const ground = profile.flatMap((p): [number, number][] =>
    p.ground === undefined ? [] : [[x(p.distance), y(p.ground)]],
  );
  const [start, end] = [profile[0], profile.at(-1)];
  const at = obstacle ? obstacle.distance / distance : 1;
  const lineAt = (f: number) => (start?.line ?? 0) + ((end?.line ?? 0) - (start?.line ?? 0)) * f;

  return {
    width,
    height,
    ground: path(ground),
    area: `${path(ground)}L${width},${height}L0,${height}Z`,
    seen: path([
      [0, y(lineAt(0))],
      [x(distance * at), y(lineAt(at))],
    ]),
    hidden: obstacle
      ? path([
          [x(distance * at), y(lineAt(at))],
          [width, y(lineAt(1))],
        ])
      : '',
    ...(obstacle ? { obstacle: [x(obstacle.distance), y(lineAt(at))] as [number, number] } : {}),
  };
};

/** A profile as an SVG element's markup: the ground in grey, the line green up to the obstacle, red past it */
export const profileSvg = (profile: Profile): string =>
  `<svg viewBox="0 0 ${profile.width} ${profile.height}" width="100%" role="img" aria-label="The relief under the line">` +
  `<path d="${profile.area}" fill="#d9d4c7"/><path d="${profile.ground}" fill="none" stroke="#7a705c" stroke-width="1.5"/>` +
  `<path d="${profile.seen}" stroke="#2f9e44" stroke-width="2.5"/><path d="${profile.hidden}" stroke="#e03131" stroke-width="2.5"/>` +
  (profile.obstacle ? `<circle cx="${profile.obstacle[0]}" cy="${profile.obstacle[1]}" r="4" fill="#e03131"/>` : '') +
  '</svg>';
