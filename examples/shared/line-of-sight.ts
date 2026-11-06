/** Lines of sight from the Aiguille du Midi (TypeScript and React): where it looks, the points it looks at */
import type { LineOfSightResult, SightPoint } from 'isard';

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
