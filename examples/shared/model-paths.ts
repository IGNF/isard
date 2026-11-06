/** Trucks going round the Place Charles-de-Gaulle and people walking round the Arc de Triomphe: paths of models at the
 * map's time, their animations played with it (the trucks' wheels, the walkers' steps) */
import type { ModelAnimation, ModelInstance } from 'isard';

/** The Arc de Triomphe */
const CENTER: [number, number] = [2.29504, 48.87378];
/** The ring of the roundabout the trucks drive on (metres from the arch) */
const RADIUS = 62;
/** 30 km/h */
const SPEED = 30 / 3.6;
/** A truck's lap, in milliseconds */
const LAP = ((2 * Math.PI * RADIUS) / SPEED) * 1000;
/** The clock's loop: four laps of the trucks, one of the walkers */
export const LOOP = 4 * LAP;
/** A walker's pace (m/s), and the circle round the arch it makes in a loop (metres from the arch) */
const PACE = 1.4;
const WALK = (PACE * LOOP) / 1000 / (2 * Math.PI);
/** Points of a lap */
const STEPS = 90;
/** Trucks on the ring, walkers round the arch */
const TRUCKS = 12;
const WALKERS = 10;

/** The arch seen from above the avenue Kléber, tilted */
export const CAMERA = { center: CENTER, zoom: 17.6, pitch: 55, bearing: -30 };

const SAMPLES = 'https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models';
export const TRUCK = `${SAMPLES}/CesiumMilkTruck/glTF-Binary/CesiumMilkTruck.glb`;
export const WALKER = `${SAMPLES}/CesiumMan/glTF-Binary/CesiumMan.glb`;

/** The city's trees' crowns, a summer green */
export const CROWN: [number, number, number, number] = [0.2, 0.42, 0.12, 1];

/** The clips played at the map's time: the wheels turning as fast as the trucks go (a turn in the clip's 1.25 s, 0.64 m
 * wheels at 30 km/h: 2.6 times as fast), the walkers' steps at their pace */
export const WHEELS: ModelAnimation = { clock: true, speed: 2.6 };
export const STRIDE: ModelAnimation = { clock: true, speed: 1 };

/** The point at `radius` metres from the arch, at angle `a` (radians from the east, anticlockwise) */
const around = (radius: number, a: number): [number, number] => [
  CENTER[0] + (radius * Math.cos(a)) / (111_320 * Math.cos((CENTER[1] * Math.PI) / 180)),
  CENTER[1] + (radius * Math.sin(a)) / 110_540,
];

/** `laps` laps of a circle over the clock's loop, from `start` (a fraction of a lap), anticlockwise or not */
const circle = (radius: number, laps: number, start: number, anticlockwise = true) => ({
  points: Array.from({ length: laps * STEPS + 1 }, (_, i) =>
    around(radius, (start + ((anticlockwise ? 1 : -1) * i) / STEPS) * 2 * Math.PI),
  ),
  times: Array.from({ length: laps * STEPS + 1 }, (_, i) => (i / (laps * STEPS)) * LOOP),
});

/** Each truck from its own place on the ring, anticlockwise (the way round a French roundabout) */
export const INSTANCES: ModelInstance[] = Array.from({ length: TRUCKS }, (_, k) => ({
  path: circle(RADIUS, 4, k / TRUCKS),
  heading: 0,
  scale: 1.5,
}));

/** Each walker from its own place round the arch, the other way */
export const WALKING: ModelInstance[] = Array.from({ length: WALKERS }, (_, k) => ({
  path: circle(WALK, 1, k / WALKERS, false),
}));
