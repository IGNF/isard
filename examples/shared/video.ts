/** A video thrown onto the Hôtel de Ville of Paris from the middle of its square, as a projector would at a show */
import type { ProjectorCamera, QuadCorners } from 'isard';

/** MDN's sample video (CC0): a flower opening */
export const VIDEO = 'https://interactive-examples.mdn.mozilla.net/media/cc0-videos/flower.mp4';

/** The square and the building's front, from the west, tilted */
export const CAMERA = { center: [2.3517, 48.8567] as [number, number], zoom: 18.6, pitch: 62, bearing: 85 };

/** The BD TOPO buildings round the square (WFS bounding box) */
export const AROUND: [number, number, number, number] = [2.3485, 48.855, 2.3545, 48.8582];

/** The projector: in the middle of the square, 8 m up, looking east at the building's front */
export const PROJECTOR: ProjectorCamera = {
  position: [2.3512, 48.85675],
  height: 8,
  direction: 100,
  tilt: 5,
  fov: 45,
  range: 250,
};

/** A screen standing in the square, facing west: 16 m by 9 m, 2 m above the ground */
export const SCREEN: QuadCorners = [
  [2.3514, 48.856922, 11],
  [2.3514, 48.856778, 11],
  [2.3514, 48.856778, 2],
  [2.3514, 48.856922, 2],
];
