/**
 * The values of a style for the features the page lists itself (the labels, the volumes, the buildings' roofs, the
 * military symbols): a constant as it is, a function called for each feature, a MapLibre expression evaluated in Rust
 * for all of them in one call (`isard_layers::feature_layers::values`, through the features module).
 */

import { type Filter, isExpression, type Size, type Styled } from '../data/features.ts';
import { featuresModule } from '../data/files.ts';
import { valueAtZoom, zoomStops } from '../map/module.api.ts';
import { evaluateFeatures } from '../wasm/isard_features.js';

/** What `evaluateFeatures` answers */
interface Evaluated {
  /** Per expression, its value for each feature */
  values: unknown[][];
  /** Whether the filter keeps each feature, null without one */
  kept: boolean[] | null;
  /** The operators isard does not know */
  unsupported: string[];
}

/** The values of a style for a list of features */
export interface StyleValues<P> {
  /** The value for feature `i` of the list of a field of the style: null where an expression gives none */
  of<T>(value: Styled<T, P>, i: number): T;
  /** Whether the filter keeps feature `i` of the list */
  keeps(i: number): boolean;
}

/** Operators already warned about */
const warned = new Set<string>();

const warnOf = (operators: readonly string[]): void => {
  operators
    .filter((op) => !warned.has(op))
    .forEach((op) => {
      warned.add(op);
      console.warn(`isard: the style expression "${op}" is not supported`);
    });
};

/** Whether an expression reads a property whose name another expression gives, or all of them (`properties`) */
const computesNames = (expression: unknown): boolean =>
  Array.isArray(expression) &&
  (expression[0] === 'properties' ||
    ((expression[0] === 'get' || expression[0] === 'has') && typeof expression[1] !== 'string') ||
    expression.some(computesNames));

/** Every text in an expression: the names of the properties it may read among them */
const textsIn = (expression: unknown): string[] => {
  if (typeof expression === 'string') return [expression];

  return Array.isArray(expression) ? expression.flatMap(textsIn) : [];
};

/** The features' properties the expressions may read, as JSON: all of them for a name an expression computes */
const jsonOf = (properties: readonly unknown[], expressions: readonly unknown[]): string => {
  if (expressions.some(computesNames)) return JSON.stringify(properties);

  const names = [...new Set(expressions.flatMap(textsIn))];

  return JSON.stringify(
    properties.map((p) => {
      const read: Record<string, unknown> = {};

      if (typeof p === 'object' && p !== null) {
        for (const name of names) if (name in p) read[name] = Reflect.get(p, name);
      }

      return read;
    }),
  );
};

/** The values of the fields of `style` and of its filter for the features of these `properties`, the first of them the
 * feature `first` of its layer (the index its functions are given) */
export const styleValues = <P>(
  style: object,
  properties: readonly P[],
  filter?: Filter<P> | undefined,
  first = 0,
): StyleValues<P> => {
  const expressions = Object.values(style).filter(isExpression);
  const filterExpression = filter === undefined || typeof filter === 'function' ? undefined : filter;
  /** Each expression's values */
  const values = new Map<unknown, readonly unknown[]>();
  let kept: readonly boolean[] | null = null;

  if (properties.length > 0 && (expressions.length > 0 || filterExpression)) {
    featuresModule();

    const evaluated: Evaluated = JSON.parse(
      evaluateFeatures(
        JSON.stringify(expressions),
        filterExpression && JSON.stringify(filterExpression),
        jsonOf(properties, [...expressions, filterExpression]),
      ),
    );

    warnOf(evaluated.unsupported);
    kept = evaluated.kept;
    expressions.forEach((expression, k) => {
      values.set(expression, evaluated.values[k] ?? []);
    });
  }

  return {
    of: <T>(value: Styled<T, P>, i: number): T => {
      if (typeof value === 'function') return (value as (p: P, i: number) => T)(properties[i] as P, first + i);

      const ofFeatures = values.get(value);

      return (ofFeatures ? ofFeatures[i] : value) as T;
    },
    keeps: (i) => (typeof filter === 'function' ? filter(properties[i] as P, first + i) : (kept?.[i] ?? true)),
  };
};

/** Value of zoom stops at a zoom */
export const interpolate = (size: Size, zoom: number): number =>
  typeof size === 'number' ? size : valueAtZoom(Float64Array.from(size.flat()), zoom);

/** Up to four stops as zooms then values, as the engine takes them; constant if a number */
export const stops = (size: Size): Float32Array =>
  Float32Array.from(zoomStops(Float64Array.from(Array.isArray(size) ? size.flat() : [0, size])));
