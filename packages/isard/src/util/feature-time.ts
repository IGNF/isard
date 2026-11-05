/**
 * The features shown at the map's time (`time` of the feature and extrusion layers, of 3D Tiles): each from the date in
 * its `start` property, until the one in its `end` (excluded); a feature without one stands from always, or for ever.
 */

import type { FeatureTime } from '../types.ts';

/** A date read from a property: a year (up to 9999), milliseconds since 1970, or a date in text (`Date.parse`);
 * undefined for anything else */
export const dateOf = (value: unknown): number | undefined => {
  if (typeof value === 'number' && Number.isFinite(value))
    return Math.abs(value) <= 9999 ? Date.UTC(value, 0, 1) : value;
  if (typeof value === 'string' && value.trim() !== '') {
    const year = Number(value);

    if (Number.isInteger(year) && Math.abs(year) <= 9999) return Date.UTC(year, 0, 1);

    const parsed = Date.parse(value);

    return Number.isNaN(parsed) ? undefined : parsed;
  }
  if (value instanceof Date) return value.getTime();

  return undefined;
};

/** When each feature stands: its start and end (ms) in pairs, -Infinity and Infinity where it has none */
export const spansOf = (properties: readonly unknown[], { start, end }: FeatureTime): Float64Array => {
  const spans = new Float64Array(properties.length * 2);
  const read = (p: unknown, key: string | undefined) =>
    key !== undefined && typeof p === 'object' && p !== null ? dateOf(Reflect.get(p, key)) : undefined;

  properties.forEach((p, i) => {
    spans[2 * i] = read(p, start) ?? Number.NEGATIVE_INFINITY;
    spans[2 * i + 1] = read(p, end) ?? Number.POSITIVE_INFINITY;
  });

  return spans;
};

/** Whether feature `i` stands at `now` (ms) */
export const standsAt = (spans: Float64Array, i: number, now: number): boolean =>
  (spans[2 * i] ?? Number.NEGATIVE_INFINITY) <= now && now < (spans[2 * i + 1] ?? Number.POSITIVE_INFINITY);

/** Two masks of the same features alike */
export const sameMask = (a: Uint8Array | undefined, b: Uint8Array): boolean =>
  a !== undefined && a.length === b.length && a.every((v, i) => v === b[i]);
