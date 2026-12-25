import { describe, expect, spyOn, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { decode } from '../../src/data/mvt.ts';
import {
  type Context,
  color,
  evaluate,
  filter,
  flatExtrusion,
  isExpression,
  type Json,
  type StyleLayer,
  styleRasters,
} from '../../src/style/vectorstyle.ts';
import { isRecord } from '../../src/util/guards.ts';
import initVectorTiles from '../../src/wasm/isard_vector_tiles.js';

// The tiles' reader, in the vector tiles module (built by `bun run build`)
await initVectorTiles({
  module_or_path: readFileSync(join(import.meta.dir, '../../src/wasm/isard_vector_tiles_bg.wasm')),
});

const ctx: Context = {
  zoom: 12,
  type: 'LineString',
  properties: { name: 'Seine', class: 'river', width: 4, rank: 2, empty: '' },
};

/** A style layer's property for a feature, `fallback` where it gives none; an array that is no expression is a literal
 * (`text-font`, `line-dasharray`) */
const value = (layer: StyleLayer, group: 'paint' | 'layout', key: string, at: Context, fallback: unknown) => {
  const given = layer[group]?.[key];

  if (given === undefined) return fallback;

  return (Array.isArray(given) && !isExpression(given) ? given : evaluate(given, at)) ?? fallback;
};

describe('evaluate', () => {
  test('constants, legacy functions, lookups', () => {
    expect(evaluate(3, ctx)).toBe(3);
    expect(
      evaluate(
        {
          stops: [
            [10, 1],
            [14, 5],
          ],
        },
        ctx,
      ),
    ).toBe(3);
    expect(evaluate({ property: 'class', type: 'categorical', stops: [['river', 'blue']] }, ctx)).toBe('blue');
    expect(evaluate(['get', 'name'], ctx)).toBe('Seine');
    expect(evaluate(['has', 'nope'], ctx)).toBe(false);
    expect(evaluate(['zoom'], ctx)).toBe(12);
    expect(evaluate(['geometry-type'], ctx)).toBe('LineString');
    expect(evaluate(['literal', ['a', 'b']], ctx)).toEqual(['a', 'b']);
  });

  test('arithmetic', () => {
    expect(evaluate(['+', ['get', 'width'], 1, 2], ctx)).toBe(7);
    expect(evaluate(['-', 10, ['get', 'width']], ctx)).toBe(6);
    expect(evaluate(['-', 3], ctx)).toBe(-3);
    expect(evaluate(['*', ['get', 'width'], ['zoom']], ctx)).toBe(48);
    expect(evaluate(['/', 9, 3], ctx)).toBe(3);
    expect(evaluate(['%', 9, 4], ctx)).toBe(1);
    expect(evaluate(['^', 2, 10], ctx)).toBe(1024);
    expect(evaluate(['min', 3, 1, 2], ctx)).toBe(1);
    expect(evaluate(['max', 3, 1, 2], ctx)).toBe(3);
    expect(evaluate(['abs', -2], ctx)).toBe(2);
    expect(evaluate(['round', -2.5], ctx)).toBe(-3);
    expect(evaluate(['floor', 2.7], ctx)).toBe(2);
    expect(evaluate(['ceil', 2.1], ctx)).toBe(3);
    expect(evaluate(['sqrt', 16], ctx)).toBe(4);
  });

  test('strings and conversions', () => {
    expect(evaluate(['concat', ['get', 'name'], ' ', ['get', 'rank']], ctx)).toBe('Seine 2');
    expect(evaluate(['upcase', ['get', 'name']], ctx)).toBe('SEINE');
    expect(evaluate(['downcase', 'ABC'], ctx)).toBe('abc');
    expect(evaluate(['to-string', ['get', 'width']], ctx)).toBe('4');
    expect(evaluate(['to-number', '12.5'], ctx)).toBe(12.5);
    expect(evaluate(['to-number', 'x', '', 7], ctx)).toBe(7);
    expect(evaluate(['to-boolean', ['get', 'empty']], ctx)).toBe(false);
    expect(evaluate(['to-boolean', ['get', 'name']], ctx)).toBe(true);
    expect(evaluate(['coalesce', ['get', 'nope'], ['get', 'name']], ctx)).toBe('Seine');
    expect(
      evaluate(['format', ['get', 'name'], {}, ' (', {}, ['get', 'class'], { 'font-scale': 0.8 }, ')', {}], ctx),
    ).toBe('Seine (river)');
  });

  test('decisions and interpolation', () => {
    expect(evaluate(['case', ['==', ['get', 'class'], 'road'], 1, ['>', ['get', 'width'], 3], 2, 3], ctx)).toBe(2);
    expect(evaluate(['match', ['get', 'class'], ['lake', 'river'], 'water', 'other'], ctx)).toBe('water');
    expect(evaluate(['step', ['zoom'], 0, 10, 1, 13, 2], ctx)).toBe(1);
    expect(evaluate(['interpolate', ['linear'], ['zoom'], 10, 0, 14, 8], ctx)).toBe(4);
    expect(evaluate(['interpolate', ['linear'], ['zoom'], 10, '#000000', 14, '#ffffff'], ctx)).toBe(
      'rgba(128,128,128,1)',
    );
    expect(evaluate(['in', 'ei', ['get', 'name']], ctx)).toBe(true);
    expect(evaluate(['in', 'river', ['literal', ['lake', 'river']]], ctx)).toBe(true);
  });

  test('an unsupported operator gives null, with one warning', () => {
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);

    expect(evaluate(['distance', ['literal', {}]], ctx)).toBeNull();
    expect(evaluate(['distance', ['literal', {}]], ctx)).toBeNull();
    expect(warn).toHaveBeenCalledTimes(1);
    warn.mockRestore();
  });

  test('literal arrays are not expressions', () => {
    expect(isExpression(['Source Sans Pro Regular'])).toBe(false);
    expect(isExpression(['get', 'name'])).toBe(true);
    expect(isExpression([1, 2])).toBe(false);
  });
});

describe('a backdrop', () => {
  test("flatExtrusion: a building's layer as a flat fill in its color and opacity, its height left out", () => {
    const raised: StyleLayer = {
      id: 'building-3d',
      type: 'fill-extrusion',
      'source-layer': 'building',
      minzoom: 14,
      paint: {
        'fill-extrusion-color': '#d9d0c9',
        'fill-extrusion-opacity': 0.8,
        'fill-extrusion-height': ['get', 'render_height'],
      },
    };

    expect(flatExtrusion(raised)).toEqual({
      id: 'building-3d',
      type: 'fill',
      'source-layer': 'building',
      minzoom: 14,
      paint: { 'fill-color': '#d9d0c9', 'fill-opacity': 0.8 },
    });

    const water: StyleLayer = { id: 'water', type: 'fill' };

    expect(flatExtrusion(water)).toBe(water);
  });
});

describe('styleRasters', () => {
  const shade = { tiles: 'https://example.org/shade/{z}/{x}/{y}.png', maxzoom: 6, tileSize: 256 };
  const background: StyleLayer = { id: 'background', type: 'background', paint: { 'background-color': '#f8f4f0' } };
  const relief: StyleLayer = {
    id: 'natural_earth',
    type: 'raster',
    source: 'ne2_shaded',
    maxzoom: 7,
    paint: { 'raster-opacity': ['interpolate', ['linear'], ['zoom'], 0, 0.6, 6, 0.1] },
  };
  const water: StyleLayer = { id: 'water', type: 'fill', 'source-layer': 'water' };

  test('a raster layer of the style: its source, its opacity at a zoom, none out of its zoom range', () => {
    const { rasters, under } = styleRasters([background, relief, water], { ne2_shaded: shade });

    expect(rasters.map((r) => r.source)).toEqual([shade]);
    expect(rasters[0]?.opacityAt(0)).toBeCloseTo(0.6);
    expect(rasters[0]?.opacityAt(3)).toBeCloseTo(0.35);
    expect(rasters[0]?.opacityAt(7)).toBe(0);
    // The background before it is drawn under it
    expect(under).toBe(1);
  });

  test('a fill before the raster layer stays over it; a style without a raster layer, or with a hidden one: none', () => {
    expect(styleRasters([background, water, relief], { ne2_shaded: shade }).under).toBe(0);
    expect(styleRasters([background, water], { ne2_shaded: shade })).toEqual({ rasters: [], under: 0 });

    const hidden = { ...relief, layout: { visibility: 'none' } };

    expect(styleRasters([background, hidden, water], { ne2_shaded: shade })).toEqual({ rasters: [], under: 0 });
    // A source the style does not have
    expect(styleRasters([relief], {}).rasters).toEqual([]);
  });
});

describe('filter', () => {
  test('legacy filters', () => {
    expect(filter(['==', 'class', 'river'], ctx)).toBe(true);
    expect(filter(['!=', 'class', 'river'], ctx)).toBe(false);
    expect(filter(['in', 'class', 'lake', 'river'], ctx)).toBe(true);
    expect(filter(['!in', 'class', 'lake', 'river'], ctx)).toBe(false);
    expect(filter(['has', 'name'], ctx)).toBe(true);
    expect(filter(['!has', 'name'], ctx)).toBe(false);
    expect(filter(['==', '$type', 'LineString'], ctx)).toBe(true);
    expect(filter(['all', ['>=', 'width', 4], ['<', 'rank', 3]], ctx)).toBe(true);
    expect(filter(['none', ['==', 'class', 'road']], ctx)).toBe(true);
  });

  test('expression filters', () => {
    expect(filter(['==', ['get', 'class'], 'river'], ctx)).toBe(true);
    expect(filter(['all', ['>', ['get', 'width'], 3], ['!', ['has', 'nope']]], ctx)).toBe(true);
    expect(filter(['in', ['get', 'class'], ['literal', ['road', 'path']]], ctx)).toBe(false);
    expect(filter(true, ctx)).toBe(true);
    expect(filter(undefined, ctx)).toBe(true);
  });

  test('legacy and expression parts mixed', () => {
    const mixed: Json = ['all', ['==', 'class', 'river'], ['>=', ['zoom'], 10]];

    expect(filter(mixed, ctx)).toBe(true);
    expect(filter(mixed, { ...ctx, zoom: 8 })).toBe(false);
    expect(filter(['any', ['==', 'class', 'road'], ['==', ['get', 'rank'], 2]], ctx)).toBe(true);
  });

  test('an unsupported operator drops the feature', () => {
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);

    expect(filter(['within', ['literal', {}]], ctx)).toBe(false);
    warn.mockRestore();
  });
});

describe('color', () => {
  test('colors', () => {
    expect(color('#ff0000')).toEqual([1, 0, 0, 1]);
    expect(color('navy')?.[2]).toBeCloseTo(0x80 / 255, 6);
    expect(color(['get', 'x'])).toBeUndefined();
  });
});

// ── The contract with MapLibre (`tests/fixtures/maplibre-style.json`, made by `scripts/test/maplibre-style-fixture.ts`) ──

type Properties = Record<string, string | number | boolean>;
/** A value of the fixture: a color as `{ rgba }`, an expression the reference refuses as `{ error }` */
type Expected = Json;

interface StyleFixture {
  reference: string;
  tolerance: number;
  context: { zoom: number; geometryType: number; properties: Properties };
  expressions: {
    name: string;
    type: string;
    expression: Json;
    zoom: number;
    properties?: Properties;
    expected: Expected;
  }[];
  filters: { name: string; filter: Json; properties?: Properties; geometryType?: number; expected: boolean }[];
  defaults: Record<string, Json>;
  styles: {
    name: string;
    style: string;
    tile: string;
    cases: [
      layer: string,
      group: 'paint' | 'layout',
      name: string,
      zoom: number,
      feature: number,
      expected: Expected,
    ][];
    filters: [layer: string, zoom: number, feature: number, expected: boolean][];
  }[];
}

const root = join(import.meta.dir, '../../../..');
const fixture = JSON.parse(readFileSync(join(root, 'tests/fixtures/maplibre-style.json'), 'utf8')) as StyleFixture;
const gunzipped = (file: string) => new Uint8Array(gunzipSync(readFileSync(join(root, file))));
const GEOMETRY = ['Unknown', 'Point', 'LineString', 'Polygon'];

/** Whether a value matches the reference's, within the fixture's tolerance (and `colors` more for colors) */
const matches = (actual: unknown, expected: Expected, colors = 0): boolean => {
  const near = (a: unknown, b: number, more = 0) =>
    typeof a === 'number' && (Math.abs(a - b) <= fixture.tolerance + more || (Number.isNaN(a) && Number.isNaN(b)));

  if (expected === null || (isRecord(expected) && 'error' in expected)) return actual === null || actual === undefined;
  if (isRecord(expected) && expected.nan === true) return Number.isNaN(actual);
  if (isRecord(expected) && Array.isArray(expected.rgba)) {
    const rgba = color(actual);

    return rgba !== undefined && expected.rgba.every((c, i) => near(rgba[i], Number(c), colors));
  }
  if (typeof expected === 'number') return near(typeof actual === 'string' ? Number(actual) : actual, expected);
  if (Array.isArray(expected)) {
    return (
      Array.isArray(actual) &&
      actual.length === expected.length &&
      expected.every((e, i) => matches(actual[i], e, colors))
    );
  }

  return actual === expected;
};

/**
 * Where the TypeScript evaluation differs from MapLibre's, known: it is kept for the SDK's jobs outside the vector tiles'
 * own (labels, images of tiles, trees), the vector tiles' styles evaluated in Rust (`isard-layers::maplibre_style`,
 * held by the same fixture in `crates/domain/layers/tests/maplibre_style.rs`)
 */
const KNOWN_EXPRESSIONS = new Map<string, string>([
  ...['sin', 'cos', 'tan', 'asin', 'acos', 'atan of a property', 'asin past 1: not a number'].map(
    (n) => [n, 'not supported (#461)'] as const,
  ),
  ...['to-rgba of a hexadecimal color', 'to-rgba of rgba()', 'to-rgba: the alpha of transparent'].map(
    (n) => [n, 'not supported (#462)'] as const,
  ),
  ...[
    'slice of a string',
    'slice of a string from the end',
    'slice of a string by its characters',
    'slice of a list',
    'slice past the end',
    'index-of in a string',
    'index-of from an index',
    'index-of by characters',
    'index-of not found',
    'index-of in a list',
    'index-of from a negative index',
  ].map((n) => [n, 'not supported (#463)'] as const),
  ...[
    'let and var',
    'let of two names',
    'an inner let hides the outer name',
    'a let in a sum',
    'let reading the zoom',
  ].map((n) => [n, 'not supported (#464)'] as const),
  ['to-number of an empty string, then a fallback', 'an empty string skipped, where MapLibre reads it as 0'],
  ['interpolate of colors', 'an interpolated color rounded to 1/255'],
  ['interpolate of colors with alphas', 'an interpolated color rounded to 1/255'],
  ['legacy zoom function of colors', 'an interpolated color rounded to 1/255'],
  ['legacy identity property function', 'gives the number where MapLibre gives it, not its default'],
  ...[
    'legacy property function of texts without its type, on a color: interpolated, so a text is no value',
    'legacy zoom function of images: the lower stop',
    'legacy zoom function of numbers on a property that does not interpolate',
  ].map(
    (n) => [n, 'a legacy function without its type read without its property: categorical or interpolated'] as const,
  ),
  ...['< of a missing property and a number', "< of a number's text and a number", '>= of a number and a boolean'].map(
    (n) => [n, 'values of two types compared as numbers, where MapLibre refuses them'] as const,
  ),
  ['to-number of null', 'null skipped, where MapLibre reads it as 0'],
  ...['interpolate-hcl of colors', 'interpolate-hcl from a gray', 'interpolate-lab of colors'].map(
    (n) => [n, 'colors interpolated in RGB whatever the space'] as const,
  ),
  ['interpolate cubic-bezier', 'cubic-bezier interpolated linearly'],
]);
/** Filters where the TypeScript evaluation differs from MapLibre's, known */
const KNOWN_FILTERS = new Map<string, string>([
  ['expression of a missing property', 'a missing property is undefined, never equal to null'],
  ["legacy < of a number's text and a number", 'values of two types compared as numbers'],
]);
/** A color interpolated by the TypeScript evaluation, written as CSS with its channels rounded to 1/255 */
const ROUNDED = 0.5 / 255;

describe(`the contract with MapLibre (tests/fixtures/maplibre-style.json, ${fixture.reference})`, () => {
  const context = (properties: Properties = fixture.context.properties, zoom = fixture.context.zoom, type = 2) => ({
    zoom,
    properties,
    type: GEOMETRY[type] ?? 'Unknown',
  });

  test.each(fixture.expressions.map((c) => [c.name, c] as const))('expression: %s', (name, c) => {
    const actual = evaluate(c.expression, context(c.properties, c.zoom));

    expect({ name, matches: matches(actual, c.expected) }).toEqual({ name, matches: !KNOWN_EXPRESSIONS.has(name) });
  });
  test.each(fixture.filters.map((c) => [c.name, c] as const))('filter: %s', (name, c) => {
    const holds = filter(c.filter, context(c.properties, fixture.context.zoom, c.geometryType));

    expect(holds).toBe(KNOWN_FILTERS.has(name) ? !c.expected : c.expected);
  });
  test.each(fixture.styles.map((s) => [s.name, s] as const))("a style's values and filters: %s", (_, s) => {
    const style = JSON.parse(new TextDecoder().decode(gunzipped(s.style))) as { layers: StyleLayer[] };
    const layers = new Map(style.layers.map((l) => [l.id, l]));
    const tile = decode(gunzipped(s.tile));
    const feature = (layer: StyleLayer, index: number) => tile.get(layer['source-layer'] ?? '')?.features[index];
    const differences: string[] = [];

    s.cases.forEach(([id, group, name, zoom, index, expected]) => {
      const layer = layers.get(id);
      const f = layer && feature(layer, index);
      const ctx = context(f?.properties ?? {}, zoom, f?.type ?? 2);
      const actual = layer && value(layer, group, name, ctx, fixture.defaults[`${group}.${name}`]);

      if (!matches(actual, expected, ROUNDED)) differences.push(`${id} ${name} z${zoom} #${index}`);
    });
    s.filters.forEach(([id, zoom, index, expected]) => {
      const layer = layers.get(id);
      const f = layer && feature(layer, index);

      if (layer && f && filter(layer.filter, context(f.properties, zoom, f.type)) !== expected) {
        differences.push(`${id} filter z${zoom} #${index}`);
      }
    });
    expect(differences).toEqual([]);
  });
});
