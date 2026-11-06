/** A photo of the Hôtel de Ville of Paris thrown onto the BD TOPO's buildings from where it was taken */
import type { ProjectorCamera } from 'isard';

/** Robot8A's photo of the front (Panoramax, 2024, CC BY-SA 4.0) */
export const PHOTO =
  'https://panoramax.openstreetmap.fr/derivates/e9/b0/1e/e3/0b13-4cfc-b518-584c97012e8b/sd.jpg';

/** The square and the building's front, from the west */
export const VIEW = { center: [2.3517, 48.8567] as [number, number], zoom: 18.9, pitch: 62, bearing: 105 };

/** The BD TOPO buildings round the square (WFS bounding box) */
export const AROUND: [number, number, number, number] = [2.3485, 48.855, 2.3545, 48.8582];

/** The camera: where the photo was taken and its heading (the picture's), at eye height; its tilt up at the tower and
 * its angle of view fitted to the front (a phone's photo, upright: 43° across, 55° up) */
export const CAMERA: ProjectorCamera = {
  position: [2.351269, 48.856956],
  height: 1.6,
  direction: 119,
  tilt: 26.5,
  fov: 43,
  range: 300,
};
