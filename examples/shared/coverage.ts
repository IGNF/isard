/** A radar's coverage over the valley of Grenoble (TypeScript, React, web component and React Native): where it stands,
 * what it covers, an aircraft flying at the altitude shown */
import type { ModelAnimation, ModelInstance, ViewshedOptions } from 'isard';

/** Over the radar on its summit from the south, Grenoble on the left, Belledonne on the right */
export const CAMERA = { center: [5.889, 45.188] as [number, number], zoom: 11, pitch: 60, bearing: -10 };

/** What the panel offers: the coverage at an altitude (metres), or the volume the radar covers in space */
export type Coverage = number | 'volume';
export const COVERAGES: readonly Coverage[] = [1500, 2500, 4000, 'volume'];
/** A coverage's button */
export const coverageName = (coverage: Coverage) => (coverage === 'volume' ? 'In space' : `${coverage} m`);
/** The aircraft's altitude for a coverage (the volume: 2500 m) */
export const flightAltitude = (coverage: Coverage) => (coverage === 'volume' ? 2500 : coverage);
/** Farther out for the volume, low over the plain to the south: the dome of its 40 km in view */
export const VOLUME_CAMERA = { center: [5.86, 44.95] as [number, number], zoom: 8.35, pitch: 72, bearing: -10 };
/** The camera of a coverage */
export const cameraOf = (coverage: Coverage) => (coverage === 'volume' ? VOLUME_CAMERA : CAMERA);

/** Where the radar stands: the Croix de Chamrousse (2253 m) */
const POSITION: [number, number] = [5.904, 45.1261];

/** The radar 15 m up on the summit, all round, 40 km; its coverage at an altitude, or its volume (what the relief
 * hides of it in red) */
export const radar = (coverage: Coverage): ViewshedOptions => ({
  position: POSITION,
  height: 15,
  range: 40_000,
  ...(coverage === 'volume' ? { volume: true } : { altitude: coverage }),
  visibleColor: '#2f9e44',
  hiddenColor: '#e03131',
  opacity: 0.6,
});

/** The radar's place, a point named for its label */
export const SITE = {
  type: 'FeatureCollection' as const,
  features: [
    {
      type: 'Feature' as const,
      properties: { name: 'Radar' },
      geometry: { type: 'Point' as const, coordinates: POSITION },
    },
  ],
};
/** Its mark: a white disc ringed dark */
export const MARK = { color: '#fff', radius: 6, strokeColor: '#1f2933', strokeWidth: 2.5 };
/** Its name above it, over the coverage's colors */
export const LABEL = {
  size: 15,
  color: '#1f2933',
  haloColor: '#fff',
  haloWidth: 2,
  anchor: 'bottom' as const,
  offset: [0, -0.8] as [number, number],
  overlap: true,
};

/** Cesium's aircraft (Apache 2.0) */
export const AIRCRAFT =
  'https://raw.githubusercontent.com/CesiumGS/cesium/main/Apps/SampleData/models/CesiumAir/Cesium_Air.glb';
/** Its propellers' clip at the map's time, at their pace in the clock played 20 times as fast */
export const PROPELLER: ModelAnimation = { clock: true, speed: 0.05 };

/** 300 km/h */
const SPEED = 300 / 3.6;
/** The circuit up the Grésivaudan, from Grenoble towards Pontcharra and back, its legs 700 m from its middle: under
 * 1300 m of relief all along, to be flown from 1500 m */
const FROM: [number, number] = [5.745, 45.205];
const TO: [number, number] = [5.985, 45.395];
const HALF = 700;
/** Metres a degree of latitude, and of longitude in the valley */
const NORTH = 110_540;
const EAST = 111_320 * Math.cos((45.3 * Math.PI) / 180);
/** Points of a leg, of a turn */
const LEG = 24;
const TURN = 12;
/** Times the aircraft is drawn larger than it is, to be seen from the camera's distance */
const SCALE = 120;

/** The circuit's points (metres east and north): a leg up on the south-east side, a turn, a leg down, a turn */
const circuit = (): [number, number][] => {
  const [ax, ay] = [FROM[0] * EAST, FROM[1] * NORTH];
  const [dx, dy] = [TO[0] * EAST - ax, TO[1] * NORTH - ay];
  const length = Math.hypot(dx, dy);
  const [ux, uy] = [dx / length, dy / length];
  // The right of the way up, and the middle 300 m to that side, along the valley's floor
  const [px, py] = [uy, -ux];
  const [ox, oy] = [ax + 300 * px, ay + 300 * py];
  const leg = (up: boolean) =>
    Array.from({ length: LEG + 1 }, (_, i): [number, number] => {
      const t = up ? i / LEG : 1 - i / LEG;
      const side = up ? HALF : -HALF;

      return [ox + dx * t + px * side, oy + dy * t + py * side];
    });
  const turn = (end: boolean) =>
    Array.from({ length: TURN - 1 }, (_, k): [number, number] => {
      const a = (Math.PI * (k + 1)) / TURN;
      const [cx, cy] = end ? [ox + dx, oy + dy] : [ox, oy];
      const sign = end ? 1 : -1;

      return [
        cx + sign * (px * HALF * Math.cos(a) + ux * HALF * Math.sin(a)),
        cy + sign * (py * HALF * Math.cos(a) + uy * HALF * Math.sin(a)),
      ];
    });

  return [...leg(true), ...turn(true), ...leg(false), ...turn(false), ...leg(true).slice(0, 1)];
};

const POINTS = circuit();
/** Metres flown at each point of the circuit */
const ALONG = POINTS.map(([x, y], i) => {
  const [px, py] = POINTS[i - 1] ?? [x, y];

  return Math.hypot(x - px, y - py);
});

ALONG.forEach((d, i) => {
  ALONG[i] = d + (ALONG[i - 1] ?? 0);
});

/** A lap of the circuit (ms of the map's clock), played 20 times as fast: about 40 s */
const LAP = ((ALONG.at(-1) ?? 0) / SPEED) * 1000;
export const PLAY = { range: [0, LAP] as [number, number], speed: 20 };

/** The aircraft flying the circuit at `altitude` above the sea, a lap over the clock's loop */
export const flight = (altitude: number): ModelInstance[] => [
  {
    path: {
      points: POINTS.map(([x, y]) => [x / EAST, y / NORTH, altitude]),
      times: ALONG.map((d) => (d / SPEED) * 1000),
    },
    scale: SCALE,
  },
];
