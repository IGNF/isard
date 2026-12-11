/**
 * A style value evaluated for a feature in TypeScript: what the volumes (`city/volumes.ts`), the labels and icons
 * (`cartography/symbols.ts`), the military symbols (`defense/symbols.ts`), the networks' widths
 * (`networks/network.ts`) and the buildings' roofs (`city/extrusions.ts`) still evaluate here until their slices port
 * them. The lines, circles, fills and the buildings' colors and heights are evaluated in Rust
 * (`isard_layers::feature_layers::style`): a second implementation, dated.
 */

import type { Filter, Size, Styled } from '../data/features.ts';
import { isRecord } from '../util/guards.ts';
import { evaluate as evaluateExpression, filter as filterExpression, isExpression } from './vectorstyle.ts';

/** Up to four stops as zooms then values, constant if a number */
export const stops = (size: Size): [number, number, number, number, number, number, number, number] => {
  if (!Array.isArray(size)) {
    // A style function may return nothing for a feature without the property: 0
    const v = Number.isFinite(size) ? size : 0;

    return [0, 0, 0, 0, v, v, v, v];
  }

  // More than four: resampled at four zooms over their range
  const resampled = (): [number, number][] => {
    const z0 = size[0]?.[0] ?? 0;
    const z1 = size.at(-1)?.[0] ?? 0;

    return [0, 1, 2, 3].map((k): [number, number] => {
      const z = z0 + ((z1 - z0) * k) / 3;

      return [z, interpolate(size, z)];
    });
  };
  const s = size.length > 4 ? resampled() : size;
  const at = (k: number) => s[Math.min(k, s.length - 1)] ?? [0, 0];

  return [at(0)[0], at(1)[0], at(2)[0], at(3)[0], at(0)[1], at(1)[1], at(2)[1], at(3)[1]];
};

/** Value of zoom stops at a zoom */
export const interpolate = (size: Size, zoom: number): number => {
  if (typeof size === 'number') return size;

  const first = size[0];

  if (!first) return 0;
  if (zoom <= first[0]) return first[1];

  const k = size.findIndex(([z], i) => i > 0 && zoom <= z);

  if (k < 0) return size.at(-1)?.[1] ?? 0;

  const [z0, v0] = size[k - 1] ?? first;
  const [z1, v1] = size[k] ?? first;

  return v0 + ((v1 - v0) * (zoom - z0)) / Math.max(z1 - z0, 1e-9);
};

/** What an expression sees of a feature: its properties (none for what is not a record), no zoom */
const expressionContext = (properties: unknown) => ({
  zoom: 0,
  properties: isRecord(properties) ? properties : {},
  type: '',
});

export const evaluate = <T, P>(value: Styled<T, P>, properties: P, index: number): T => {
  if (typeof value === 'function') return (value as (p: P, i: number) => T)(properties, index);
  if (isExpression(value)) return evaluateExpression(value, expressionContext(properties)) as T;

  return value as T;
};

/** Whether a filter keeps a feature: its predicate's answer, or its expression's */
export const passes = <P>(filter: Filter<P>, properties: P, index: number): boolean =>
  typeof filter === 'function' ? filter(properties, index) : filterExpression(filter, expressionContext(properties));
