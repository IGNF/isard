/** The gestures the example turns on and off, with their labels; the view it opens on */
import type { Gestures, LonLat } from 'isard';

/** The gestures turned on and off by a checkbox each */
export const SWITCHES = [
  ['dragPan', 'Drag to pan'],
  ['dragRotate', 'Right drag to turn and tilt'],
  ['rotateAroundPointer', 'Turn around the pointer'],
  ['scrollZoom', 'Wheel zoom'],
  ['doubleClickZoom', 'Double click zoom'],
  ['touch', 'Two fingers'],
  ['keyboard', 'Keyboard'],
  ['inertia', 'Inertia'],
] as const satisfies readonly (readonly [keyof Gestures, string])[];

/** Notre-Dame and the Île de la Cité, tilted */
export const CAMERA = { center: [2.3499, 48.853] as LonLat, zoom: 16.5, pitch: 50, bearing: -20 };

/** Where the eye stands at street level: the parvis, facing the cathedral */
export const STREET = { lonLat: [2.3478, 48.8533] as LonLat, bearing: 95, height: 20 };
