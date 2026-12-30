/**
 * The values of a style for the features the page lists itself (the labels, the volumes, the buildings' roofs, the
 * military symbols): a constant as it is, a function called for each feature, a MapLibre expression evaluated in Rust
 * for all of them at once (`isard_layers::feature_layers::values`, through the engine, loaded before any map has a layer),
 * the properties it reads given a column each.
 */

import {
  type Feature,
  type Filter,
  type Identified,
  identitiesOf,
  isExpression,
  readsIdentities,
  type Size,
  type Styled,
} from '../data/features.ts';
import { loadedEngine } from '../engine-loader.ts';
import { valueAtZoom, zoomStops } from '../generated/map/module.ts';
import type { FeatureExpressions } from '../generated/wasm/isard_webgpu.js';
import { isRecord } from '../util/guards.ts';
import { Lru } from '../util/lru.ts';
import { warnOfUnsupported } from './unsupported.ts';

/** The features a style is evaluated for */
export interface FeatureList<P> {
  readonly properties: readonly P[];
  /** The feature of an index, for the expressions that read its geometry type or its id; without it they have none */
  readonly feature?: ((index: number) => Identified | undefined) | undefined;
}

/** GeoJSON features as a style is evaluated for them */
export const listOf = <P>(features: readonly Feature<P>[]): FeatureList<P> => ({
  properties: features.map((f) => f.properties),
  feature: (index) => features[index],
});

/** The values of a style for a list of features */
export interface StyleValues<P> {
  /** The value for feature `i` of the list, one the filter keeps, of a field of the style: null where an expression
   * gives none */
  of<T>(value: Styled<T, P>, i: number): T | null;
  /** Whether the filter keeps feature `i` of the list */
  keeps(i: number): boolean;
}

/** Expressions compiled, and what Rust says of them */
interface Compiled {
  /** Compiled and evaluated in Rust */
  readonly module: FeatureExpressions;
  /** The properties they read */
  readonly names: readonly string[];
  /** Whether they may read any other, its name computed */
  readonly computesNames: boolean;
  /** Whether they read the features' geometry types or ids */
  readonly readsIdentities: boolean;
}

/** How many sets of expressions are kept compiled */
const COMPILED = 16;

/** The last expressions compiled, by their JSON: a layer's are asked again for each slice of its features, each time
 * its data changes */
const compiled = new Lru<string, Compiled>(COMPILED, ({ module }) => module.free());

const compile = (written: readonly unknown[], filter: unknown): Compiled => {
  const key = JSON.stringify([written, filter]);
  const known = compiled.get(key);

  if (known) return known;

  const { FeatureExpressions } = loadedEngine();
  const module = new FeatureExpressions(
    JSON.stringify(written),
    filter === undefined ? undefined : JSON.stringify(filter),
  );
  const made = {
    module,
    names: module.names(),
    computesNames: module.computesNames(),
    readsIdentities: readsIdentities([written, filter]),
  };

  warnOfUnsupported(module.unsupported());
  compiled.set(key, made);

  return made;
};

/** A property of each feature, undefined where a feature does not have it */
const columnOf = (properties: readonly unknown[], name: string): unknown[] =>
  properties.map((p) => (isRecord(p) ? p[name] : undefined));

/** A property's value as Rust gives it: a date as its text, null for none, an object, a BigInt, or a number that is not
 * finite. A list is the page's own: the runs of a label's text are objects, which no value of an expression is */
const valueGiven = (value: unknown): unknown => {
  if (value instanceof Date) return value.toJSON();
  if (typeof value === 'number') return Number.isFinite(value) ? value : null;

  return typeof value === 'string' || typeof value === 'boolean' || Array.isArray(value) ? value : null;
};

/** The values of an expression that is only a property (`["get", name]`) or a literal, one a feature or a single one:
 * they are on the page already, sending them to Rust and back would only cost time. Undefined for any other */
const valuesOnPage = (expression: readonly unknown[], properties: readonly unknown[]): unknown[] | undefined => {
  const [operator, argument] = expression;

  if (expression.length !== 2) return undefined;
  if (operator === 'literal') return [argument];

  return operator === 'get' && typeof argument === 'string'
    ? columnOf(properties, argument).map(valueGiven)
    : undefined;
};

/** A place no value has: the feature does not have the property (`isard_layers::feature_layers::values::ABSENT`) */
const ABSENT = 0xffffffff;

/** The property `name` of the features given to the expressions: finite numbers as they are, else each distinct value
 * once as JSON (`valueGiven`), and the place of each feature's among them (many features
 * share a few texts). Typed arrays filled in a loop: `from` goes through an iterator, twice slower on thousands of
 * features */
const giveColumn = (module: FeatureExpressions, name: string, column: readonly unknown[]): void => {
  if (column.every((value) => value === undefined || Number.isFinite(value))) {
    const numbers = new Float64Array(column.length);
    const absent: number[] = [];

    column.forEach((value, i) => {
      if (typeof value === 'number') numbers[i] = value;
      else absent.push(i);
    });
    module.setNumbers(name, numbers, new Uint32Array(absent));

    return;
  }

  const places = new Map<unknown, number>();
  const ofFeatures = new Uint32Array(column.length).fill(ABSENT);

  column.forEach((value, i) => {
    if (value === undefined) return;

    const known = places.get(value);

    ofFeatures[i] = known ?? places.size;
    if (known === undefined) places.set(value, places.size);
  });
  module.setValues(name, JSON.stringify([...places.keys()].map(valueGiven)), ofFeatures);
};

/** The expressions and the filter compiled, what they read of the features given to them, what `ask` asks of
 * them for these features */
const withFeatures = <T>(
  written: readonly unknown[],
  filter: unknown,
  { properties, feature }: FeatureList<unknown>,
  ask: (module: FeatureExpressions) => T,
): T => {
  const { module, names, computesNames, readsIdentities } = compile(written, filter);
  const read = computesNames ? new Set([...names, ...properties.flatMap((p) => Object.keys(p ?? {}))]) : names;

  try {
    read.forEach((name) => {
      giveColumn(module, name, columnOf(properties, name));
    });
    if (readsIdentities && feature) {
      const { types, ids } = identitiesOf(feature, properties.length);

      module.setIdentities(types, ids);
    }

    return ask(module);
  } finally {
    module.clear();
  }
};

/** The values of each expression: one a feature, or a single one for them all */
const valuesOf = (
  expressions: readonly (readonly unknown[])[],
  features: FeatureList<unknown>,
): Map<unknown, ArrayLike<unknown>> => {
  const { properties } = features;
  const values = new Map<unknown, ArrayLike<unknown>>();
  const written: unknown[] = [];

  expressions.forEach((expression) => {
    const given = valuesOnPage(expression, properties);

    if (given) values.set(expression, given);
    else written.push(expression);
  });

  if (written.length > 0 && properties.length > 0)
    withFeatures(written, undefined, features, (module) => {
      written.forEach((expression, k) => {
        const given = module.values(k, properties.length);

        values.set(expression, typeof given === 'string' ? JSON.parse(given) : given);
      });
    });

  return values;
};

/** Whether the filter keeps each feature, undefined without one */
const keptBy = <P>(
  filter: Filter<P> | undefined,
  features: FeatureList<P>,
  first: number,
): ArrayLike<unknown> | undefined => {
  const { properties } = features;

  if (typeof filter === 'function') return properties.map((p, i) => filter(p, first + i));
  if (filter === undefined || properties.length === 0) return undefined;

  return withFeatures([], filter, features, (module) => module.kept(properties.length));
};

/** The features of a list a filter `kept` */
const thoseKept = <P>({ properties, feature }: FeatureList<P>, kept: ArrayLike<unknown>): FeatureList<P> => {
  const indices = [...properties.keys()].filter((i) => kept[i]);

  return { properties: properties.filter((_, i) => kept[i]), feature: feature && ((k) => feature(indices[k] ?? -1)) };
};

/** The values of the fields of `style` and of its filter for these `features`, the first of them the
 * feature `first` of its layer (the index its functions are given). The filter first: the expressions are evaluated
 * for the features it keeps only, a few of many in a basemap's layer */
export const styleValues = <P>(
  style: object,
  features: FeatureList<P>,
  filter?: Filter<P> | undefined,
  first = 0,
): StyleValues<P> => {
  const { properties } = features;
  const expressions = Object.values(style).filter(isExpression);
  const kept = keptBy(filter, features, first);
  /** The features evaluated, and the place of each feature among them */
  const evaluated = kept ? thoseKept(features, kept) : features;
  const places = new Uint32Array(kept && expressions.length > 0 ? properties.length : 0);
  let place = 0;

  places.forEach((_, i) => {
    places[i] = place;
    if (kept?.[i]) place += 1;
  });

  const values = valuesOf(expressions, evaluated);

  return {
    of: <T>(value: Styled<T, P>, i: number): T | null => {
      if (typeof value === 'function') return (value as (p: P, i: number) => T)(properties[i] as P, first + i);

      const given = values.get(value);

      if (!given) return value as T;

      const ofFeature = given[given.length === 1 ? 0 : (places[i] ?? i)];

      // Among the numbers Rust gives, not a number is a feature without a value
      return (Number.isNaN(ofFeature) ? null : ofFeature) as T | null;
    },
    keeps: (i) => !kept || Boolean(kept[i]),
  };
};

/** Value of zoom stops at a zoom */
export const interpolate = (size: Size, zoom: number): number =>
  typeof size === 'number' ? size : valueAtZoom(Float64Array.from(size.flat()), zoom);

/** Up to four stops as zooms then values, as the engine takes them; constant if a number */
export const stops = (size: Size): Float32Array =>
  Float32Array.from(zoomStops(Float64Array.from(Array.isArray(size) ? size.flat() : [0, size])));
