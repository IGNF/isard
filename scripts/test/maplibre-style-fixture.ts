/**
 * Writes the MapLibre style contract test's fixture, `tests/fixtures/maplibre-style.json`, from the reference:
 * `@maplibre/maplibre-gl-style-spec` (MapLibre GL JS's own evaluation of expressions, legacy functions and filters).
 * Never edited by hand: run this again when a style, a tile or a case changes.
 *
 *   bun scripts/test/maplibre-style-fixture.ts
 *
 * Its cases, read by the Rust test (`crates/domain/layers/tests/maplibre_style.rs`):
 *
 * - `expressions`: expressions written here for the edges real styles seldom have (a missing property, `null`,
 *   coercions, legacy functions, `hsl()` colors, the operators of the workshop's katas), each with its value type, its
 *   feature and its zoom;
 * - `filters`: filters written here, legacy and expression forms;
 * - `styles`: the paint and layout properties and the filter of each layer `vectorTiles().vectors()` draws (fills,
 *   lines, circles, extrusions, backgrounds) of styles the visual tests recorded (`tests/visual/fixtures/`, read where
 *   they are), at the zooms of `ZOOMS`, on features of a recorded tile of their source (a few per source layer, by
 *   their index in it; `-1`: no feature, for a value that does not read one).
 *
 * A value is written as JSON: a number, a string (an image by its name), a boolean, `null`, a list; a color as `{ "rgba": [r, g, b, a] }`
 * (0-1, not premultiplied), NaN as `{ "nan": true }`; `{ "error": … }` where the reference refuses the expression (isard gives no value there).
 * The tolerance is the fixture's.
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { VectorTile } from '@mapbox/vector-tile';
import * as spec from '@maplibre/maplibre-gl-style-spec';
import { PbfReader } from 'pbf';

const root = join(import.meta.dir, '../..');
const version = (name: string) =>
  (JSON.parse(readFileSync(join(root, 'node_modules', name, 'package.json'), 'utf8')) as { version: string }).version;
const gunzipped = (file: string) => gunzipSync(readFileSync(join(root, file)));

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
type Properties = Record<string, string | number | boolean>;
/** A geometry type as MVT numbers it */
type GeometryType = 1 | 2 | 3;

/** The zooms each style property is evaluated at: whole, between, past the deepest level, at the deepest drawn */
const ZOOMS = [0, 5.5, 12, 14, 14.5, 18, 22, 24];
/** Features per source layer the properties are evaluated on, spread over the layer */
const FEATURES_PER_LAYER = 4;
/** The style layers `vectors()` draws */
const DRAWN = new Set(['fill', 'line', 'circle', 'fill-extrusion', 'background']);
/** The layout properties `vectors()` reads */
const LAYOUT = new Set(['line-cap', 'line-join', 'line-miter-limit', 'visibility']);

/** A value as the fixture writes it */
const written = (value: unknown): Json => {
  // Not a number, which JSON cannot write
  if (typeof value === 'number' && Number.isNaN(value)) return { nan: true };
  if (value instanceof spec.Color) return { rgba: value.rgb.map((c) => Number(c.toFixed(9))) };
  if (value instanceof spec.Formatted) return value.toString();
  // A pattern's image: its name (whether the sprite has it is the map's)
  if (value instanceof spec.ResolvedImage) return value.name;
  if (value instanceof spec.Padding || value instanceof spec.NumberArray) return value.values;
  if (Array.isArray(value)) return value.map(written);
  if (value === undefined) return null;
  if (typeof value === 'object' && value !== null) {
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, written(v)]));
  }

  return value as Json;
};

/** The value types whose properties do not interpolate (a legacy function without its type steps between its stops) */
const STEPPED = new Set(['string', 'boolean', 'resolvedImage']);

/** The property specification of a value type, for an expression of the fixture's own cases */
const typed = (type: string): Record<string, unknown> => ({
  type,
  // A legacy function without its own default falls back to it: none
  default: null,
  'property-type': 'data-driven',
  expression: { interpolated: !STEPPED.has(type), parameters: ['zoom', 'feature'] },
});

/** Numbers as JavaScript writes them (`to-string`): the shortest digits that read back, ties to even, exponents */
const WRITTEN_NUMBERS = [
  0.1 + 0.2,
  667082108456853.25,
  -0.0000025349880959552825,
  1.5e-7,
  0.000001,
  1.2345e22,
  5e-324,
  1.7976931348623157e308,
  123.456,
  -2.9582464636439276e262,
  1 / 3,
  2 ** 60,
];

/** A style value as MapLibre reads it: a list that is not an expression (`line-dasharray: [2, 1]`) is a literal */
const literal = (value: unknown): unknown =>
  Array.isArray(value) && !spec.isExpression(value) ? ['literal', value] : value;

/** An expression's value under the reference, or its error */
const evaluate = (
  expression: unknown,
  propertySpec: Record<string, unknown> | undefined,
  zoom: number,
  feature: { type: GeometryType; properties: Properties },
): Json => {
  const input = spec.isFunction(expression)
    ? spec.convertFunction(expression, propertySpec as never)
    : literal(expression);
  const parsed = spec.expression.createExpression(input, 'fixture', propertySpec as never);

  if (parsed.result !== 'success') return { error: parsed.value.map((e) => e.message).join('; ') };
  try {
    // Evaluated without its default: a null is the expression's
    return written(parsed.value.evaluateWithoutErrorHandling({ zoom }, feature as never));
  } catch (error) {
    return { error: String(error) };
  }
};

// ── The fixture's own cases ──

const CONTEXT = { name: 'Seine', class: 'river', width: 4, rank: 2, empty: '', flag: true, text: '12' };

/** The operators of one number, or of any count */
const ARITHMETIC = [
  ...['+', '*', '-', 'min', 'max', 'abs', 'round', 'floor', 'ceil', 'sqrt'],
  ...['ln', 'log10', 'log2', 'sin', 'cos', 'tan', 'asin', 'acos', 'atan'],
];
/** The operators of two numbers */
const ARITHMETIC_OF_TWO = ['+', '*', '-', '/', '%', '^', 'min', 'max'];
/** A sum in error: no feature of the fixture has the property */
const MISSING_SUM: Json = ['+', ['get', 'nope'], 1];

/** Expressions for the edges: [name, value type, expression, zoom?, properties?] */
const EXPRESSIONS: [string, string, Json, number?, Properties?][] = [
  ['a constant', 'number', 3],
  ['get', 'string', ['get', 'name']],
  ['get of a property missing', '*', ['get', 'nope']],
  // A table written in the style, looked into by a property
  ['get in an object', 'color', ['get', ['get', 'class'], ['literal', { lake: '#00f', river: '#0a0' }]]],
  ['get in an object of a key it does not have', '*', ['get', 'sea', ['literal', { river: 1 }]]],
  ['get in an object of a missing property', '*', ['get', ['get', 'nope'], ['literal', { river: 1 }]]],
  ['get in an object, then a fallback', 'number', ['coalesce', ['get', 'sea', ['literal', { river: 1 }]], 7]],
  ['get in an object of an object', 'number', ['get', 'b', ['get', 'a', ['literal', { a: { b: 3 } }]]]],
  [
    'get in an object bound by a let',
    'number',
    ['let', 't', ['literal', { river: 5 }], ['get', 'river', ['var', 't']]],
  ],
  ['get of a property named as a key', 'number', ['get', 'width', ['literal', { width: 9 }]]],
  ['has in an object', 'boolean', ['has', ['get', 'class'], ['literal', { river: 1 }]]],
  ['has in an object of a key it does not have', 'boolean', ['has', 'name', ['literal', { river: 1 }]]],
  ['typeof of an object', 'string', ['typeof', ['literal', { river: 1 }]]],
  ['has', 'boolean', ['has', 'name']],
  ['has of a property missing', 'boolean', ['has', 'nope']],
  ['zoom', 'number', ['zoom']],
  ['geometry-type', 'string', ['geometry-type']],
  ['literal list', '*', ['literal', ['a', 'b']]],
  ['arithmetic: sums of properties', 'number', ['+', ['get', 'width'], 1, 2]],
  ['arithmetic: minus', 'number', ['-', 10, ['get', 'width']]],
  ['arithmetic: negation', 'number', ['-', 3]],
  ['arithmetic: times the zoom', 'number', ['*', ['get', 'width'], ['zoom']]],
  ['arithmetic: division', 'number', ['/', 9, 3]],
  ['arithmetic: remainder', 'number', ['%', 9, 4]],
  ['arithmetic: power', 'number', ['^', 2, 10]],
  ['min', 'number', ['min', 3, 1, 2]],
  ['max', 'number', ['max', 3, 1, 2]],
  ['abs', 'number', ['abs', -2.5]],
  ['round half away from zero', 'number', ['round', -2.5]],
  ['floor', 'number', ['floor', 2.7]],
  ['ceil', 'number', ['ceil', 2.1]],
  ['sqrt', 'number', ['sqrt', 16]],
  ['ln', 'number', ['ln', ['e']]],
  ['log10', 'number', ['log10', 1000]],
  ['log2', 'number', ['log2', 8]],
  ['pi', 'number', ['pi']],
  // The workshop's kata #461
  ['sin', 'number', ['sin', ['/', ['pi'], 2]]],
  ['cos', 'number', ['cos', 0]],
  ['tan', 'number', ['tan', ['/', ['pi'], 4]]],
  ['asin', 'number', ['asin', 1]],
  ['acos', 'number', ['acos', 1]],
  ['atan of a property', 'number', ['atan', ['get', 'rank']]],
  ['asin past 1: not a number', 'number', ['asin', 2]],
  // The workshop's kata #462
  ['to-rgba of a hexadecimal color', '*', ['to-rgba', '#ff8000']],
  ['to-rgba of rgba()', '*', ['to-rgba', ['rgba', 10, 20, 30, 0.5]]],
  ['to-rgba: the alpha of transparent', 'number', ['at', 3, ['to-rgba', 'transparent']]],
  ['to-rgba of what is not a color', '*', ['to-rgba', ['to-color', ['get', 'name']]]],
  // The workshop's kata #463
  ['slice of a string', 'string', ['slice', ['get', 'name'], 1, 3]],
  ['slice of a string from the end', 'string', ['slice', ['get', 'name'], -2]],
  ['slice of a string by its characters', 'string', ['slice', 'Rhône 🌊 Saône', 6, 7]],
  ['slice of a list', '*', ['slice', ['literal', [1, 2, 3, 4]], 1, -1]],
  ['slice past the end', 'string', ['slice', ['get', 'name'], 2, 99]],
  ['slice of what is neither', '*', ['slice', ['get', 'rank'], 1]],
  ['index-of in a string', 'number', ['index-of', 'n', ['get', 'name']]],
  ['index-of from an index', 'number', ['index-of', 'e', ['get', 'name'], 2]],
  ['index-of by characters', 'number', ['index-of', 'Saône', 'Rhône 🌊 Saône']],
  ['index-of not found', 'number', ['index-of', 'x', ['get', 'name']]],
  ['index-of in a list', 'number', ['index-of', 'river', ['literal', ['lake', 'river']]]],
  ['index-of from a negative index', 'number', ['index-of', 'e', ['get', 'name'], -2]],
  ['index-of in what is neither', 'number', ['index-of', 'river', ['get', 'rank']]],
  // The workshop's kata #464
  ['let and var', 'number', ['let', 'w', ['get', 'width'], ['*', ['var', 'w'], ['var', 'w']]]],
  ['let of two names', 'number', ['let', 'a', 1, 'b', 2, ['+', ['var', 'a'], ['var', 'b']]]],
  ['an inner let hides the outer name', 'number', ['let', 'x', 2, ['let', 'x', ['*', ['var', 'x'], 10], ['var', 'x']]]],
  ['a let in a sum', 'number', ['let', 'x', 2, ['+', ['let', 'x', 5, ['var', 'x']], ['var', 'x']]]],
  ['let reading the zoom', 'number', ['let', 'z', ['zoom'], ['*', ['var', 'z'], 2]]],
  // A circle's `circle-blur` (#465): per feature, following the zoom
  ['circle-blur by a property', 'number', ['interpolate', ['linear'], ['get', 'rank'], 0, 0, 4, 1]],
  ['circle-blur by the zoom', 'number', ['interpolate', ['linear'], ['zoom'], 10, 0, 14, 1], 13],
  ['circle-blur by the zoom and a property', 'number', ['*', ['get', 'width'], ['/', ['zoom'], 100]], 12.5],
  // Strings and conversions
  ['concat', 'string', ['concat', ['get', 'name'], ' ', ['get', 'rank']]],
  ['upcase', 'string', ['upcase', ['get', 'name']]],
  ['downcase', 'string', ['downcase', ['get', 'name']]],
  ['to-string of a number', 'string', ['to-string', ['get', 'rank']]],
  ['to-string of a boolean', 'string', ['to-string', ['get', 'flag']]],
  ['to-string of null', 'string', ['to-string', ['get', 'nope']]],
  ['to-number of a string', 'number', ['to-number', ['get', 'text']]],
  ['to-number of an empty string, then a fallback', 'number', ['to-number', ['get', 'empty'], 7]],
  ['to-number of a boolean', 'number', ['to-number', ['get', 'flag']]],
  ['to-boolean of an empty string', 'boolean', ['to-boolean', ['get', 'empty']]],
  ['to-boolean of a number', 'boolean', ['to-boolean', ['get', 'rank']]],
  ['to-boolean of null', 'boolean', ['to-boolean', ['get', 'nope']]],
  ['number assertion, then its fallback', 'number', ['number', ['get', 'name'], ['get', 'rank']]],
  ['string assertion', 'string', ['string', ['get', 'rank'], ['get', 'name']]],
  ['typeof', 'string', ['typeof', ['get', 'rank']]],
  ['length of a string', 'number', ['length', ['get', 'name']]],
  ['length of a list', 'number', ['length', ['literal', [1, 2, 3]]]],
  ['at', '*', ['at', 1, ['literal', ['a', 'b', 'c']]]],
  ['coalesce', 'string', ['coalesce', ['get', 'nope'], ['get', 'name']]],
  ['coalesce of nothing', '*', ['coalesce', ['get', 'nope'], ['get', 'nope2']]],
  // Decisions
  ['! of a comparison', 'boolean', ['!', ['==', ['get', 'class'], 'river']]],
  ['all', 'boolean', ['all', ['>', ['get', 'width'], 3], ['==', ['get', 'class'], 'river']]],
  ['any', 'boolean', ['any', ['<', ['get', 'width'], 3], ['==', ['get', 'class'], 'lake']]],
  ['== of a number and a string', 'boolean', ['==', ['get', 'rank'], '2']],
  ['!= of a missing property', 'boolean', ['!=', ['get', 'nope'], 'x']],
  ['< of strings', 'boolean', ['<', ['get', 'name'], 'Tamise']],
  ['>= of numbers', 'boolean', ['>=', ['get', 'width'], 4]],
  ['to-string of a list', 'string', ['to-string', ['literal', [1, 2]]]],
  ['concat of a list of texts', 'string', ['concat', ['literal', ['a', 'b"']], '!']],
  ['to-string of an object', 'string', ['to-string', ['literal', { a: 1, b: [true, null] }]]],
  ['to-color of a list', 'color', ['to-color', ['literal', [255, 0, 0]]]],
  ['to-color of a list with an alpha', 'color', ['to-color', ['literal', [255, 0, 0, 0.5]]]],
  ['to-color of a list out of range', 'color', ['to-color', ['literal', [300, 0, 0]]]],
  ['rgb out of range', 'color', ['rgb', 300, 0, 0]],
  ['rgba of an alpha out of range', 'color', ['rgba', 0, 0, 0, 2]],
  ['case of a text', 'string', ['case', ['get', 'class'], 'yes', 'other']],
  ['upcase of a number', 'string', ['upcase', ['get', 'rank']]],
  ['downcase of a number', 'string', ['downcase', ['get', 'rank']]],
  ['in a string', 'boolean', ['in', 'ei', ['get', 'name']]],
  ['in a list', 'boolean', ['in', ['get', 'class'], ['literal', ['lake', 'river']]]],
  ['case', 'string', ['case', ['>', ['get', 'width'], 5], 'wide', ['>', ['get', 'width'], 3], 'mid', 'thin']],
  ['match of a label', 'string', ['match', ['get', 'class'], 'lake', 'blue', 'river', 'teal', 'grey']],
  ['match of labels', 'string', ['match', ['get', 'class'], ['lake', 'river'], 'water', 'land']],
  ['match falling through', 'string', ['match', ['get', 'class'], 'lake', 'blue', 'grey']],
  ['step of the zoom', 'number', ['step', ['zoom'], 1, 10, 2, 13, 3]],
  ['step under its first stop', 'number', ['step', ['zoom'], 1, 13, 2], 9],
  ['interpolate linear of the zoom', 'number', ['interpolate', ['linear'], ['zoom'], 10, 1, 14, 5]],
  ['interpolate exponential of the zoom', 'number', ['interpolate', ['exponential', 1.5], ['zoom'], 10, 1, 14, 5]],
  ['interpolate past its last stop', 'number', ['interpolate', ['linear'], ['zoom'], 10, 1, 11, 5]],
  ['interpolate of a property', 'number', ['interpolate', ['linear'], ['get', 'width'], 0, 0, 8, 16]],
  ['interpolate of colors', 'color', ['interpolate', ['linear'], ['zoom'], 10, 'red', 14, 'blue']],
  [
    'interpolate of colors with alphas',
    'color',
    ['interpolate', ['linear'], ['zoom'], 10, 'red', 14, 'rgba(0,0,255,0.5)'],
  ],
  [
    'interpolate of lists',
    '*',
    ['interpolate', ['linear'], ['zoom'], 10, ['literal', [0, 0]], 14, ['literal', [4, 8]]],
  ],
  // Colors
  ['a hexadecimal color', 'color', '#ff8000'],
  ['a short hexadecimal color with its alpha', 'color', '#f808'],
  ['rgb()', 'color', 'rgb(10, 20, 30)'],
  ['rgba() with spaces and a slash', 'color', 'rgb(10 20 30 / 50%)'],
  ['hsl()', 'color', 'hsl(35, 8%, 85%)'],
  ['hsla()', 'color', 'hsla(210, 50%, 40%, 0.5)'],
  ['a named color', 'color', 'steelblue'],
  ['transparent', 'color', 'transparent'],
  ['rgb expression', 'color', ['rgb', 255, 128, 0]],
  ['rgba expression', 'color', ['rgba', 255, 128, 0, 0.25]],
  ['to-color of a property', 'color', ['to-color', ['get', 'name'], '#123456']],
  // Legacy functions
  [
    'legacy zoom function',
    'number',
    {
      stops: [
        [10, 1],
        [14, 5],
      ],
    },
  ],
  [
    'legacy zoom function, exponential',
    'number',
    {
      base: 1.4,
      stops: [
        [10, 1],
        [14, 5],
      ],
    },
  ],
  [
    'legacy zoom function under its first stop',
    'number',
    {
      stops: [
        [13, 1],
        [14, 5],
      ],
    },
  ],
  [
    'legacy zoom function of colors',
    'color',
    {
      stops: [
        [10, '#000000'],
        [14, '#ffffff'],
      ],
    },
  ],
  [
    'legacy interval function',
    'number',
    {
      type: 'interval',
      stops: [
        [10, 1],
        [13, 5],
      ],
    },
  ],
  [
    'legacy categorical property function, its default',
    'string',
    { property: 'class', type: 'categorical', stops: [['lake', 'blue']], default: 'grey' },
  ],
  ['legacy identity property function', 'number', { property: 'width', type: 'identity' }],
  [
    'legacy property function of texts without its type, on a color: interpolated, so a text is no value',
    'color',
    {
      property: 'class',
      stops: [
        ['lake', 'blue'],
        ['river', 'red'],
      ],
    },
  ],
  [
    'legacy zoom function of images: the lower stop',
    'resolvedImage',
    {
      stops: [
        [10, 'dots'],
        [14, 'hatch'],
      ],
    },
    13,
  ],
  [
    'legacy zoom function of numbers on a property that does not interpolate',
    'string',
    {
      stops: [
        [10, 'a'],
        [14, 'b'],
      ],
    },
    13.9,
  ],
  // Comparisons of two types: false (MapLibre's)
  ['< of a missing property and a number', 'boolean', ['<', ['get', 'nope'], 5]],
  ["< of a number's text and a number", 'boolean', ['<', ['get', 'text'], 5], 12, { text: '3' }],
  ['>= of a number and a boolean', 'boolean', ['>=', ['get', 'rank'], ['get', 'flag']]],
  ['to-number of null', 'number', ['to-number', ['get', 'nope'], 5]],
  ['to-number of a binary text', 'number', ['to-number', ['get', 'text'], 0], 12, { text: '0b101' }],
  ['to-number of an octal text', 'number', ['to-number', ['get', 'text'], 0], 12, { text: '0o17' }],
  ['to-number of INFINITY, then its fallback', 'number', ['to-number', ['get', 'text'], 7], 12, { text: 'INFINITY' }],
  ['upcase of an accented text', 'string', ['upcase', 'Rhône']],
  ['downcase of an accented text', 'string', ['downcase', 'ÉTÉ']],
  ['interpolate-hcl of colors', 'color', ['interpolate-hcl', ['linear'], ['zoom'], 10, 'red', 14, 'blue']],
  ['interpolate-hcl from a gray', 'color', ['interpolate-hcl', ['linear'], ['zoom'], 10, 'white', 14, 'blue']],
  ['interpolate-lab of colors', 'color', ['interpolate-lab', ['linear'], ['zoom'], 10, 'red', 14, 'blue']],
  [
    'interpolate cubic-bezier',
    'number',
    ['interpolate', ['cubic-bezier', 0.42, 0, 0.58, 1], ['zoom'], 10, 0, 14, 100],
    11,
  ],
  ...WRITTEN_NUMBERS.map((n, i): [string, string, Json] => [
    `to-string of number ${i + 1}`,
    'string',
    ['to-string', n],
  ]),
  [
    'legacy exponential property function',
    'number',
    {
      property: 'width',
      stops: [
        [0, 0],
        [8, 16],
      ],
    },
  ],
  // Arithmetic on a missing property: an evaluation error, whatever is around it
  ...ARITHMETIC.map((operator): [string, string, Json] => [
    `${operator} of a missing property`,
    'number',
    [operator, ['get', 'nope']],
  ]),
  ...ARITHMETIC_OF_TWO.flatMap((operator): [string, string, Json][] => [
    [`${operator} of a missing property and a number`, 'number', [operator, ['get', 'nope'], 2]],
    [`${operator} of a number and a missing property`, 'number', [operator, 2, ['get', 'nope']]],
  ]),
  ['arithmetic on a missing property, coalesced within', 'number', ['+', ['coalesce', ['get', 'nope'], 3], 1]],
  ['arithmetic on a missing property, to-number within', 'number', ['+', ['to-number', ['get', 'nope']], 1]],
  ['arithmetic on a number asserted, then its fallback', 'number', ['+', ['number', ['get', 'nope'], 3], 1]],
  ['arithmetic on a number asserted, none', 'number', ['+', ['number', ['get', 'nope']], 1]],
  ['coalesce does not catch arithmetic', 'number', ['coalesce', MISSING_SUM, 5]],
  ['coalesce before arithmetic on a missing property', 'number', ['coalesce', ['get', 'width'], MISSING_SUM]],
  ['number does not catch arithmetic', 'number', ['number', MISSING_SUM, 5]],
  ['to-number does not catch arithmetic', 'number', ['to-number', MISSING_SUM, 5]],
  ['to-string of arithmetic on a missing property', 'string', ['to-string', MISSING_SUM]],
  ['to-color of arithmetic on a missing property', 'color', ['to-color', ['to-string', MISSING_SUM], 'red']],
  ['to-boolean of arithmetic on a missing property', 'boolean', ['to-boolean', MISSING_SUM]],
  ['concat of arithmetic on a missing property', 'string', ['concat', 'a', MISSING_SUM]],
  ['typeof of arithmetic on a missing property', 'string', ['typeof', MISSING_SUM]],
  ['rgb of arithmetic on a missing property', 'color', ['rgb', MISSING_SUM, 0, 0]],
  ['interpolate of arithmetic on a missing property', 'number', ['interpolate', ['linear'], MISSING_SUM, 0, 1, 9, 5]],
  ['interpolate of one stop: its input not evaluated', 'number', ['interpolate', ['linear'], MISSING_SUM, 0, 7]],
  [
    'interpolate to arithmetic on a missing property',
    'number',
    ['interpolate', ['linear'], ['zoom'], 10, 1, 14, MISSING_SUM],
  ],
  ['step of arithmetic on a missing property', 'number', ['step', MISSING_SUM, 1, 5, 2]],
  ['match of arithmetic on a missing property', 'string', ['match', MISSING_SUM, 1, 'one', 'other']],
  ['== of arithmetic on a missing property', 'boolean', ['==', MISSING_SUM, 1]],
  ['!= of arithmetic on a missing property', 'boolean', ['!=', MISSING_SUM, 1]],
  ['> of arithmetic on a missing property', 'boolean', ['>', MISSING_SUM, 0]],
  ['! of arithmetic on a missing property', 'boolean', ['!', ['>', MISSING_SUM, 0]]],
  ['case tested by arithmetic on a missing property', 'number', ['case', ['>', MISSING_SUM, 0], 1, 2]],
  ['case whose branch not taken is in error', 'number', ['case', ['has', 'nope'], MISSING_SUM, 2]],
  ['any settled before arithmetic on a missing property', 'boolean', ['any', ['has', 'name'], ['>', MISSING_SUM, 0]]],
  ['any after arithmetic on a missing property', 'boolean', ['any', ['>', MISSING_SUM, 0], ['has', 'name']]],
  ['all settled before arithmetic on a missing property', 'boolean', ['all', ['has', 'nope'], ['>', MISSING_SUM, 0]]],
  ['all after arithmetic on a missing property', 'boolean', ['all', ['>', MISSING_SUM, 0], ['has', 'name']]],
  ['let in error, read', 'number', ['let', 's', MISSING_SUM, ['coalesce', ['var', 's'], 5]]],
  ['let in error, not read', 'number', ['let', 's', MISSING_SUM, ['case', ['has', 'nope'], ['var', 's'], 5]]],
  // A value missing elsewhere than in arithmetic; `coalesce` around it tells an error, which it does not catch, from
  // null
  ['case tested by a missing property', 'number', ['coalesce', ['case', ['get', 'nope'], 1, 2], 5]],
  ['! of a missing property', 'boolean', ['coalesce', ['!', ['get', 'nope']], true]],
  ['all of a missing property', 'boolean', ['coalesce', ['all', ['get', 'nope'], ['has', 'name']], true]],
  ['any of a missing property', 'boolean', ['any', ['get', 'nope'], ['has', 'name']]],
  ['any settled before a missing property', 'boolean', ['any', ['has', 'name'], ['get', 'nope']]],
  ['>= of a missing property, coalesced', 'boolean', ['coalesce', ['>=', 3, ['get', 'nope']], true]],
  [
    'interpolate of colors to a missing property',
    'color',
    ['interpolate', ['linear'], ['zoom'], 10, 'red', 14, ['get', 'nope']],
  ],
  [
    'interpolate from a missing property',
    'number',
    ['interpolate', ['linear'], ['zoom'], 10, ['get', 'nope'], 14, 1],
    13,
  ],
  ['downcase of a missing property', 'string', ['downcase', ['get', 'nope']]],
  ['length of a missing property', 'number', ['coalesce', ['length', ['get', 'nope']], 5]],
  ['at a missing property', '*', ['coalesce', ['at', ['get', 'nope'], ['literal', [1, 2]]], 5]],
  ['at past the end', '*', ['coalesce', ['at', 2, ['literal', [1, 2]]], 5]],
  ['slice of a missing property', 'string', ['concat', ['slice', ['get', 'nope'], 1], 'a']],
  ['slice from a missing property', 'string', ['slice', ['get', 'name'], ['get', 'nope']]],
  ['index-of in a missing property', 'number', ['coalesce', ['index-of', 'a', ['get', 'nope']], 5]],
  ['number-format of a missing property', 'string', ['number-format', ['get', 'nope'], {}]],
  ['to-color of a missing property', 'color', ['coalesce', ['to-color', ['get', 'nope']], ['to-color', 'red']]],
  ['to-number of what is not a number, coalesced', 'number', ['coalesce', ['to-number', ['get', 'name']], 5]],
  ['get of a name missing', 'number', ['coalesce', ['get', ['get', 'nope']], 5]],
  ['has of a name missing', 'boolean', ['has', ['get', 'nope']]],
  ['step to a missing property, coalesced', 'number', ['coalesce', ['step', ['zoom'], 1, 10, ['get', 'nope']], 5]],
  ['case to a missing property, coalesced', 'number', ['coalesce', ['case', ['has', 'name'], ['get', 'nope'], 1], 5]],
  [
    'image of a missing property, coalesced',
    'resolvedImage',
    ['coalesce', ['image', ['get', 'nope']], ['image', 'dots']],
  ],
  ['* of a text', 'number', ['*', ['get', 'text'], 2]],
  ['min of what is not a number', 'number', ['min', ['sqrt', -1], 3]],
  ['number asserted, none, coalesced', 'number', ['coalesce', ['number', ['get', 'nope']], 5]],
  ['case tested by < of a missing property', 'number', ['case', ['<', ['get', 'nope'], 5], 1, 2]],
  ['! of < of a missing property', 'boolean', ['!', ['<', ['get', 'nope'], 5]]],
  ['interpolate of a missing property', 'number', ['interpolate', ['linear'], ['get', 'nope'], 0, 1, 8, 5]],
  ['interpolate of what is not a number', 'number', ['interpolate', ['linear'], ['sqrt', -1], 0, 1, 8, 5]],
  [
    'interpolate to a missing property',
    'number',
    ['interpolate', ['linear'], ['zoom'], 10, 1, 14, ['get', 'nope']],
    11,
  ],
  ['step of what is not a number', 'number', ['step', ['sqrt', -1], 1, 5, 2]],
  ['step of a missing property', 'number', ['step', ['get', 'nope'], 1, 5, 2]],
  ['rgb of a missing property', 'color', ['rgb', ['get', 'nope'], 0, 0]],
  ['upcase of a missing property', 'string', ['upcase', ['get', 'nope']]],
  [
    'legacy exponential function of a missing property',
    'number',
    {
      property: 'nope',
      stops: [
        [0, 1],
        [8, 16],
      ],
    },
  ],
  [
    'legacy interval function of a missing property',
    'number',
    {
      property: 'nope',
      type: 'interval',
      stops: [
        [0, 1],
        [8, 16],
      ],
    },
  ],
  [
    'legacy exponential function of a missing property, its default',
    'number',
    {
      property: 'nope',
      stops: [
        [0, 1],
        [8, 16],
      ],
      default: 3,
    },
  ],
  ['legacy identity function of a missing property', 'number', { property: 'nope', type: 'identity' }],
  [
    'legacy identity function of a missing property, its default',
    'number',
    { property: 'nope', type: 'identity', default: 3 },
  ],
];

/** The identifier of the filters' feature */
const ID = 7;
/** Filters for the edges: [name, filter, properties?, geometry type?] */
const FILTERS: [string, Json, Properties?, GeometryType?][] = [
  ['legacy ==', ['==', 'class', 'river']],
  ['legacy == of a number and a string', ['==', 'rank', '2']],
  ['legacy !=', ['!=', 'class', 'lake']],
  ['legacy <', ['<', 'width', 5]],
  ['legacy in', ['in', 'class', 'lake', 'river']],
  ['legacy !in', ['!in', 'class', 'lake', 'river']],
  ['legacy has', ['has', 'name']],
  ['legacy !has', ['!has', 'name']],
  ['has in an object', ['has', 'name', ['literal', { river: 1 }]]],
  ['== of a table and a text', ['==', ['get', ['get', 'class'], ['literal', { river: 'water' }]], 'water']],
  ['legacy $type', ['==', '$type', 'LineString']],
  ['legacy == of $id', ['==', '$id', ID]],
  ['legacy != of $id', ['!=', '$id', ID]],
  ['legacy in of $id', ['in', '$id', 7, 8]],
  ['legacy has $id', ['has', '$id']],
  ['a text as a filter', ['get', 'class']],
  ['! of a number', ['!', ['get', 'rank']]],
  ['legacy all', ['all', ['==', 'class', 'river'], ['>=', 'width', 4]]],
  ['legacy any', ['any', ['==', 'class', 'lake'], ['>=', 'width', 5]]],
  ['legacy none', ['none', ['==', 'class', 'lake'], ['>=', 'width', 5]]],
  ['expression ==', ['==', ['get', 'class'], 'river']],
  ['expression in a list', ['in', ['get', 'class'], ['literal', ['lake', 'river']]]],
  ['expression of the zoom', ['>=', ['zoom'], 12]],
  ['expression geometry-type', ['==', ['geometry-type'], 'LineString']],
  ['expression match', ['match', ['get', 'class'], ['river', 'canal'], true, false]],
  ['expression of a missing property', ['==', ['get', 'nope'], null]],
  ['a boolean', true],
  ["legacy < of a number's text and a number", ['<', 'text', 5], { text: '3' }],
  ['expression < of a missing property', ['<', ['get', 'nope'], 5]],
  ['! of a missing property', ['!', ['get', 'nope']]],
  ['any: < of a missing property first', ['any', ['<', ['get', 'nope'], 5], ['==', ['get', 'class'], 'river']]],
  ['any: a missing property first', ['any', ['get', 'nope'], ['==', ['get', 'class'], 'river']]],
  ['legacy any: a missing property first', ['any', ['<', 'nope', 5], ['==', 'class', 'river']]],
  ['legacy none of a missing property', ['none', ['>', 'nope', 5], ['in', 'nope', 'a', 'b']]],
  ['legacy != of a missing property', ['!=', 'nope', 5]],
  ['arithmetic on a missing property', ['<', MISSING_SUM, 5]],
  ['! of arithmetic on a missing property', ['!', ['>', MISSING_SUM, 5]]],
  ['any: arithmetic on a missing property first', ['any', ['<', MISSING_SUM, 5], ['==', ['get', 'class'], 'river']]],
  ['any: settled before arithmetic', ['any', ['==', ['get', 'class'], 'river'], ['<', MISSING_SUM, 5]]],
  ['any in all: arithmetic first', ['all', ['any', ['<', MISSING_SUM, 5], ['has', 'name']], ['has', 'name']]],
];

// ── The styles ──

/** The styles, each with a tile of its source the visual tests recorded */
const STYLES = [
  [
    'Liberty, OpenFreeMap',
    'tests/visual/fixtures/1ccbbe201f3da17e3387.gz',
    'tests/visual/fixtures/b2d19b54710781f19f62.gz',
  ],
  [
    'Positron, OpenFreeMap',
    'tests/visual/fixtures/e313979dcb8dc34d5fa0.gz',
    'tests/visual/fixtures/061d47c20ed88a75358c.gz',
  ],
  [
    'PLAN IGN, standard',
    'tests/visual/fixtures/ef7edac9aac7e5fdffd3.gz',
    'tests/visual/fixtures/89b67950a7878321de96.gz',
  ],
] as const;

interface StyleLayer {
  id: string;
  type: string;
  'source-layer'?: string;
  filter?: Json;
  paint?: Record<string, Json>;
  layout?: Record<string, Json>;
}

/** A source layer's features read by the reference, those the properties are evaluated on */
const sampled = (tile: VectorTile, name: string) => {
  const layer = tile.layers[name];

  if (!layer) return [];

  const n = layer.length;
  const picks = [
    ...new Set(
      Array.from({ length: FEATURES_PER_LAYER }, (_, k) => Math.floor((k * (n - 1)) / (FEATURES_PER_LAYER - 1))),
    ),
  ];

  return picks
    .filter((i) => i < n)
    .map((index) => {
      const f = layer.feature(index);

      return { index, type: f.type as GeometryType, properties: f.properties as Properties };
    });
};

const specOf = (group: 'paint' | 'layout', type: string, name: string) =>
  (spec.latest as unknown as Record<string, Record<string, Record<string, unknown>>>)[`${group}_${type}`]?.[name];

/** The defaults of the properties the styles' cases read, by group and name */
const defaults: Record<string, Json> = {};

const styles = STYLES.map(([name, styleFile, tileFile]) => {
  const style = JSON.parse(gunzipped(styleFile).toString('utf8')) as { layers: StyleLayer[] };
  const tile = new VectorTile(new PbfReader(gunzipped(tileFile)));
  /** Per style property: layer id, group, property name, zoom, feature index (-1: none), value */
  const cases: [string, string, string, number, number, Json][] = [];
  /** Per filter: layer id, zoom, feature index, whether it holds */
  const filters: [string, number, number, boolean][] = [];

  style.layers
    .filter((l) => DRAWN.has(l.type))
    .forEach((layer) => {
      const features = layer.type === 'background' ? [] : sampled(tile, layer['source-layer'] ?? '');
      const properties = [
        ...Object.entries(layer.paint ?? {}).map(([k, v]) => ['paint', k, v] as const),
        ...Object.entries(layer.layout ?? {})
          .filter(([k]) => LAYOUT.has(k))
          .map(([k, v]) => ['layout', k, v] as const),
      ];

      properties.forEach(([group, key, value]) => {
        const propertySpec = specOf(group, layer.type, key);

        if (!propertySpec) return;
        defaults[`${group}.${key}`] = written(propertySpec.default ?? null);

        const parsed = spec.expression.createPropertyExpression(
          spec.isFunction(value) ? spec.convertFunction(value, propertySpec as never) : literal(value),
          'fixture',
          propertySpec as never,
        );
        // A source or composite expression reads the feature (a constant or camera one only the zoom)
        const featureDependent =
          parsed.result === 'success' && (parsed.value.kind === 'source' || parsed.value.kind === 'composite');
        const on = featureDependent ? features : [{ index: -1, type: 2 as GeometryType, properties: {} }];

        ZOOMS.forEach((zoom) => {
          on.forEach((f) => {
            cases.push([layer.id, group, key, zoom, f.index, evaluate(value, propertySpec, zoom, f)]);
          });
        });
      });
      if (layer.filter === undefined) return;

      const test = spec.featureFilter(layer.filter as never, 'fixture');

      ZOOMS.forEach((zoom) => {
        features.forEach((f) => {
          filters.push([layer.id, zoom, f.index, test.filter({ zoom }, f as never)]);
        });
      });
    });

  return { name, style: styleFile, tile: tileFile, cases, filters };
});

const fixture = {
  $comment: 'Made by scripts/test/maplibre-style-fixture.ts: never edited by hand',
  reference: `@maplibre/maplibre-gl-style-spec ${version('@maplibre/maplibre-gl-style-spec')}`,
  /** Numbers and color channels compared within it */
  tolerance: 1e-6,
  context: { zoom: 12, geometryType: 2, properties: CONTEXT },
  expressions: EXPRESSIONS.map(([name, type, expression, zoom = 12, properties = CONTEXT]) => ({
    name,
    type,
    expression,
    zoom,
    ...(properties === CONTEXT ? {} : { properties }),
    ...(STEPPED.has(type) ? { interpolated: false } : {}),
    expected: evaluate(expression, typed(type), zoom, { type: 2, properties }),
  })),
  filters: FILTERS.map(([name, filter, properties = CONTEXT, type = 2]) => ({
    name,
    filter,
    ...(properties === CONTEXT ? {} : { properties }),
    ...(type === 2 ? {} : { geometryType: type }),
    expected: spec
      .featureFilter(filter as never, 'fixture')
      .filter({ zoom: 12 }, { type, properties, id: ID } as never),
  })),
  defaults,
  styles,
};

writeFileSync(join(root, 'tests/fixtures/maplibre-style.json'), `${JSON.stringify(fixture)}\n`);
console.log(
  `tests/fixtures/maplibre-style.json: ${fixture.expressions.length} expressions, ${fixture.filters.length} filters, ${styles
    .map((s) => `${s.name} ${s.cases.length} values and ${s.filters.length} filters`)
    .join(', ')}`,
);
