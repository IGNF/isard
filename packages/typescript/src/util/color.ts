/**
 * CSS colors as the engine reads them (`isard_layers::maplibre_style::color`: `#rgb`, `#rgba`, `#rrggbb`,
 * `#rrggbbaa`, `rgb()`, `rgba()`, `hsl()`, `hsla()`, the named colors, `transparent`): asked of the map module,
 * which answers before the engine is loaded.
 */

import { cssColor } from '../generated/map/module.ts';

export type Rgba = [r: number, g: number, b: number, a: number];

/** A CSS color to RGBA 0-1; undefined if it is not one */
export const parseCssColor = (value: unknown): Rgba | undefined => {
  if (typeof value !== 'string') return undefined;

  const [r, g, b, a] = cssColor(value);

  return r === undefined || g === undefined || b === undefined || a === undefined ? undefined : [r, g, b, a];
};

/** Colors of values: `[[value, color], …]` in increasing values, linear in between */
export type Ramp = [value: number, color: string][];

/** A CSS color to RGBA 0-1 (see `parseCssColor`); black if unknown or missing */
export const parseColor = (color: string): [r: number, g: number, b: number, a: number] => {
  return parseCssColor(color) ?? [0, 0, 0, 1];
};
