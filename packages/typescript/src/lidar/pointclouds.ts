/**
 * The point clouds' default classes and ramp, as the page read them before the engine did
 * (`isard_layers::lidar::style`); the layer is generated from its Rust declaration (`lidar/pointclouds.api.ts`)
 */

import type { ClassStyle } from '../types.api.ts';
import { parseColor, type Ramp } from '../util/color.ts';

/** The default classes: ASPRS LAS 1.4, then IGN's LiDAR HD (64 permanent structures, 65 artefacts, 66 virtual points,
 * 67 miscellaneous buildings) */
export const CLASSIFICATIONS: Readonly<Record<number, Readonly<{ color: string; visible: boolean }>>> = {
  0: { color: '#a6a6a6', visible: true },
  1: { color: '#c8c8c8', visible: true },
  2: { color: '#b08458', visible: true },
  3: { color: '#9ccc65', visible: true },
  4: { color: '#5aa83f', visible: true },
  5: { color: '#2e7d32', visible: true },
  6: { color: '#e57352', visible: true },
  7: { color: '#ff00ff', visible: false },
  8: { color: '#ff0000', visible: true },
  9: { color: '#3d8fd6', visible: true },
  10: { color: '#8e6bb0', visible: true },
  11: { color: '#7a7a7a', visible: true },
  12: { color: '#ffe680', visible: true },
  13: { color: '#ffff00', visible: true },
  14: { color: '#ffc800', visible: true },
  15: { color: '#c89600', visible: true },
  16: { color: '#ff9632', visible: true },
  17: { color: '#b48cc8', visible: true },
  18: { color: '#ff00ff', visible: false },
  64: { color: '#8c6e5a', visible: true },
  65: { color: '#ff00ff', visible: false },
  66: { color: '#5a6ec8', visible: true },
  67: { color: '#e6966e', visible: true },
};

/** The default ramp of the altitudes, low to high */
export const ELEVATION_RAMP: Ramp = [
  [0, '#2b83ba'],
  [0.25, '#abdda4'],
  [0.5, '#ffffbf'],
  [0.75, '#fdae61'],
  [1, '#d7191c'],
];

/** The colors of the 256 classes (RGBA, alpha 0 hides one) */
export const classPalette = (overrides: Record<number, ClassStyle> = {}): Uint8Array => {
  const out = new Uint8Array(256 * 4);

  for (let code = 0; code < 256; code += 1) {
    const base = CLASSIFICATIONS[code] ?? { color: '#c8c8c8', visible: true };
    const own = overrides[code] ?? {};
    const [r = 0, g = 0, b = 0] = parseColor(own.color ?? base.color);

    out.set([r * 255, g * 255, b * 255, (own.visible ?? base.visible) ? 255 : 0], code * 4);
  }

  return out;
};
