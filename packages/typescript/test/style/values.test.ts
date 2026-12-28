/** A style's expressions evaluated for the features the page lists: what each type of property gives, read as it is by
 * the page or sent to Rust in a column */
import { describe, expect, spyOn, test } from 'bun:test';
import type { Feature, Filter } from '../../src/data/features.ts';
import { listOf, styleValues } from '../../src/style/values.ts';
import '../shared/loaded-engine.ts';

/** The values of an expression for features of these properties */
const valuesOf = (expression: unknown, properties: readonly unknown[]): unknown[] => {
  const values = styleValues({ value: expression }, { properties });

  return properties.map((_, i) => values.of(expression, i));
};

/** The property `a` read by the page alone, then in Rust (an expression around it that changes nothing) */
const PATHS: [string, unknown][] = [
  ['as it is', ['get', 'a']],
  ['in Rust', ['case', true, ['get', 'a'], 0]],
];

describe.each(PATHS)('a property read %s', (_, read) => {
  test.each<[string, unknown[], unknown[]]>([
    ['numbers', [1, -0.5, 1e21], [1, -0.5, 1e21]],
    ['numbers, one absent, one null', [1, undefined, null], [1, null, null]],
    ['numbers that are not finite', [Number.NaN, Number.POSITIVE_INFINITY, 2], [null, null, 2]],
    ['texts, their quotes and accents', ['"é"\\', '', '\n\u0001'], ['"é"\\', '', '\n\u0001']],
    ['booleans', [true, false], [true, false]],
    ['several types', [1, 'a', true, null, undefined], [1, 'a', true, null, null]],
    ['an object, which no value is', [{ b: 1 }, 1], [null, 1]],
    ['numbers that are not finite among texts', [Number.NaN, 'a', Number.NEGATIVE_INFINITY], [null, 'a', null]],
    ['lists', [[1, ['b', null]], []], [[1, ['b', null]], []]],
    ['a date', [new Date(0)], ['1970-01-01T00:00:00.000Z']],
  ])('%s', (_, given, expected) => {
    expect(
      valuesOf(
        read,
        given.map((a) => ({ a })),
      ),
    ).toEqual(expected);
  });

  test('of features without properties', () => {
    expect(valuesOf(read, [null, undefined, {}, 3])).toEqual([null, null, null, null]);
  });
});

test('the lists of a property alone and a literal are given as they are on the page, their objects kept', () => {
  const runs = [{ text: 'A6', scale: 1 }, null, { text: 'north', scale: 0.5 }];

  expect(valuesOf(['get', 'runs'], [{ runs }, {}])).toEqual([runs, null]);
  expect(valuesOf(['literal', runs], [{}, {}])).toEqual([runs, runs]);
});

test.each([['numbers only', 2] as const, ['a text among them', 'a'] as const])(
  'a number that is not finite is null to an expression, whatever the other values: %s',
  (_, other) => {
    const features = [{ a: Number.NaN }, { a: Number.POSITIVE_INFINITY }, { a: other }];
    const read = ['case', ['==', ['typeof', ['get', 'a']], 'number'], 'a number', 'none'];

    expect(valuesOf(read, features).slice(0, 2)).toEqual(['none', 'none']);
    expect(valuesOf(['coalesce', ['get', 'a'], 7], features)).toEqual([7, 7, other]);
  },
);

test('a BigInt is no value, and leaves the other features theirs', () => {
  const features = [{ a: 1n }, { a: 2 }, { a: 'b' }];

  expect(valuesOf(['get', 'a'], features)).toEqual([null, 2, 'b']);
  expect(valuesOf(['coalesce', ['get', 'a'], 'none'], features)).toEqual(['none', 2, 'b']);
});

test('nothing is left of features one of whose values could not be sent', () => {
  const expression = ['get', ['concat', 'height_', ['get', 'unit']]];

  // A list holding a BigInt has no JSON
  expect(() => valuesOf(expression, [{ unit: 'm', height_m: 3, id: [1n] }])).toThrow();
  expect(valuesOf(expression, [{ unit: 'm' }])).toEqual([null]);
});

test.each<[string, number, Record<string, number>]>([
  ['fr', 1_234_567, {}],
  ['de', 1234.5678, { 'min-fraction-digits': 1, 'max-fraction-digits': 2 }],
  ['en', 3, { 'min-fraction-digits': 2 }],
])('a number is written in the locale of its expression: %s', (locale, number, digits) => {
  const written = Intl.NumberFormat(locale, {
    minimumFractionDigits: digits['min-fraction-digits'],
    maximumFractionDigits: digits['max-fraction-digits'],
  }).format(number);

  expect(
    valuesOf(
      ['concat', ['number-format', ['get', 'pop'], { locale, ...digits }], ' inhabitants'],
      [{ pop: number }, { pop: 'many' }],
    ),
  ).toEqual([`${written} inhabitants`, ' inhabitants']);
});

test("a number without a locale is written in the page's, one of an unknown locale plainly", () => {
  expect(valuesOf(['number-format', ['get', 'pop'], {}], [{ pop: 1_234_567 }])).toEqual([(1_234_567).toLocaleString()]);
  expect(valuesOf(['number-format', ['get', 'pop'], { locale: 'not a locale' }], [{ pop: 1_234_567 }])).toEqual([
    '1234567',
  ]);
});

test('a property absent is not one that is null', () => {
  const features = [{ a: null }, {}, { a: undefined }, { a: 1 }, { a: 'b' }];

  expect(valuesOf(['has', 'a'], features)).toEqual([true, false, false, true, true]);
  expect(valuesOf(['has', 'a'], [{ a: 0 }, {}])).toEqual([true, false]);
});

test('an expression that reads nothing of the features gives them all its value', () => {
  expect(valuesOf(['literal', [1, 2]], [{}, {}, {}])).toEqual([
    [1, 2],
    [1, 2],
    [1, 2],
  ]);
  expect(valuesOf(['+', 1, 2], [{}, {}])).toEqual([3, 3]);
});

test('a property whose name an expression computes is found among all of them', () => {
  const expression = ['get', ['concat', 'height_', ['get', 'unit']]];

  expect(
    valuesOf(expression, [{ unit: 'm', height_m: 3 }, { unit: 'ft', height_ft: 9 }, { unit: 'km' }, null]),
  ).toEqual([3, 9, null, null]);
});

test('a filter and constants beside expressions, the same expressions for other features after', () => {
  const style = { floor: ['get', 'floor'], ceiling: ['+', ['get', 'floor'], 100], reference: 'sea' };
  const filter: Filter<{ floor?: number }> = ['>', ['get', 'floor'], 10];
  const read = (properties: { floor?: number }[]): unknown[] => {
    const values = styleValues(style, { properties }, filter);

    return properties.map((_, i) =>
      values.keeps(i)
        ? [values.of(style.floor, i), values.of(style.ceiling, i), values.of(style.reference, i)]
        : 'left out',
    );
  };

  expect(read([{ floor: 5 }, { floor: 20 }, {}, { floor: 30 }])).toEqual([
    'left out',
    [20, 120, 'sea'],
    'left out',
    [30, 130, 'sea'],
  ]);
  expect(read([{ floor: 40 }])).toEqual([[40, 140, 'sea']]);
  // Nothing left of the features before
  expect(read([{}])).toEqual(['left out']);
});

test('a filter function is given each feature and its index in the layer, the expressions those it keeps', () => {
  const doubled = ['*', ['get', 'a'], 2];
  const properties = [{ a: 1 }, { a: 2 }, { a: 3 }];
  const values = styleValues({ doubled }, { properties }, (p, i) => p.a !== 2 && i >= 10, 10);

  const read: unknown[] = properties.map((_, i) => values.keeps(i) && values.of(doubled, i));

  expect(read).toEqual([2, false, 6]);
});

test("a feature's id and its geometry's type are read as MapLibre does, for the features a filter keeps", () => {
  const of = (type: string, id?: number | string): Feature =>
    ({ type: 'Feature', id, geometry: { type, coordinates: [] }, properties: {} }) as unknown as Feature;
  // The map's own GeoJSON source keeps a whole number, or the one a text writes
  const features = [
    of('Point', 7),
    of('MultiPolygon', '12'),
    of('MultiLineString', 'way/3'),
    of('Polygon'),
    { ...of('Point', 0), geometry: null },
  ];
  const style = { id: ['id'], type: ['geometry-type'] };
  const values = styleValues(style, listOf(features));
  const read: unknown[] = features.map((_, i) => [values.of(style.id, i), values.of(style.type, i)]);

  expect(read).toEqual([
    [7, 'Point'],
    [12, 'Polygon'],
    [null, 'LineString'],
    [null, 'Polygon'],
    [0, 'Unknown'],
  ]);

  const polygons = styleValues(style, listOf(features), ['==', '$type', 'Polygon']);

  expect(features.map((_, i) => polygons.keeps(i))).toEqual([false, true, false, true, false]);
  expect([1, 3].map((i): unknown => polygons.of(style.id, i))).toEqual([12, null]);
});

test('more expressions than are kept compiled still give their values', () => {
  const evaluated = Array.from({ length: 40 }, (_, k) => valuesOf(['+', ['get', 'a'], k % 20], [{ a: 1 }])[0]);

  expect(evaluated).toEqual(Array.from({ length: 40 }, (_, k) => 1 + (k % 20)));
});

test('an operator isard does not know is warned about once and gives null', () => {
  const warn = spyOn(console, 'warn').mockImplementation(() => {});

  expect(valuesOf(['distance', {}], [{}])).toEqual([null]);
  expect(valuesOf(['distance', { b: 1 }], [{}])).toEqual([null]);
  expect(warn).toHaveBeenCalledTimes(1);
  warn.mockRestore();
});
