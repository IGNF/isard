/** Trucks going round the Place Charles-de-Gaulle, the Arc de Triomphe in the middle: paths of models at the map's time */
import type { ModelInstance } from 'isard';

/** The Arc de Triomphe */
const CENTER: [number, number] = [2.29504, 48.87378];
/** The ring of the roundabout the trucks drive on (metres from the arch) */
const RADIUS = 62;
/** 30 km/h */
const SPEED = 30 / 3.6;
/** A lap, in milliseconds */
export const LAP = ((2 * Math.PI * RADIUS) / SPEED) * 1000;
/** Points of a lap */
const STEPS = 90;
/** Trucks on the ring */
const TRUCKS = 12;

/** The arch seen from above the avenue Kléber, tilted */
export const CAMERA = { center: CENTER, zoom: 17.6, pitch: 55, bearing: -30 };

export const TRUCK =
  'https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models/CesiumMilkTruck/glTF-Binary/CesiumMilkTruck.glb';

/** The point of the ring at angle `a` (radians from the east, anticlockwise: the way round a French roundabout) */
const ring = (a: number): [number, number] => [
  CENTER[0] + (RADIUS * Math.cos(a)) / (111_320 * Math.cos((CENTER[1] * Math.PI) / 180)),
  CENTER[1] + (RADIUS * Math.sin(a)) / 110_540,
];

/** Each truck a lap from time 0, from its own place on the ring; the truck's front is glTF's +X: turned by -90° */
export const INSTANCES: ModelInstance[] = Array.from({ length: TRUCKS }, (_, k) => ({
  path: {
    points: Array.from({ length: STEPS + 1 }, (_, i) => ring(((k / TRUCKS + i / STEPS) * 2 * Math.PI) % (2 * Math.PI))),
    times: Array.from({ length: STEPS + 1 }, (_, i) => (i / STEPS) * LAP),
  },
  heading: 0,
  scale: 1.5,
}));
