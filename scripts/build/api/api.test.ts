/** isard's plugins of wasm-facade: its names and types per language, its patterns, and each of its targets' output for a
 * small API (`fixtures/api.json` → `fixtures/<target>.expected`; `UPDATE=1 bun test scripts/build/api` writes them
 * again) */
import { describe, expect, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { type Api, type Config, checkedApi, region, type Target } from 'wasm-facade';
import { camel, kebab, pyDoc, pyType, snake, tsType } from './model.ts';
import { modelOf } from './patterns.ts';
import { element } from './targets/element.ts';
import { python } from './targets/python.ts';
import { react } from './targets/react.ts';
import { typescript } from './targets/typescript.ts';

const fixtures = join(import.meta.dir, 'fixtures');
const api: Api = checkedApi(JSON.parse(readFileSync(join(fixtures, 'api.json'), 'utf8')));
const model = modelOf(api);

describe('names and types', () => {
  test('each language its case', () => {
    expect(camel('stroke_width')).toBe('strokeWidth');
    expect(snake('strokeWidth')).toBe('stroke_width');
    expect(kebab('maxPitch')).toBe('max-pitch');
  });

  test("Python's documentation names the API in snake_case", () => {
    expect(pyDoc('From `minZoom` to `maxZoom`, see `setValues`; `#000` kept')).toBe(
      'From `min_zoom` to `max_zoom`, see `set_values`; `#000` kept',
    );
  });

  test('a Rust type in TypeScript and in Python', () => {
    expect(tsType(api, 'Styled<Color>')).toBe('Styled<string, P>');
    expect(tsType(api, 'Option<Facing>')).toBe("'screen' | 'ground' | undefined");
    expect(pyType(api, 'Facing')).toBe('Literal["screen", "ground"]');
    expect(pyType(api, 'Styled<Size>')).toBe('float | list[tuple[float, float]] | dict[str, Any] | list[Any]');
    expect(() => tsType(api, 'Rc<u8>')).toThrow('no TypeScript');
  });

  test('a list of numbers crosses as a typed array, a list of records as an array', () => {
    expect(tsType(api, '&[f64]')).toBe('Float64Array');
    expect(tsType(api, 'Vec<u32>')).toBe('Uint32Array');
    expect(tsType(api, 'Vec<PinFile>')).toBe('PinFile[]');
    expect(pyType(api, 'Vec<f64>')).toBe('list[float]');
  });

  test('a dictionary by integer keys: a Record of numbers, a dict of ints', () => {
    expect(tsType(api, 'BTreeMap<u8, PinClass>')).toBe('Record<number, PinClass>');
    expect(tsType(api, 'HashMap<String, f64>')).toBe('Record<string, number>');
    expect(pyType(api, 'BTreeMap<u8, PinClass>')).toBe('dict[int, dict[str, Any]]');
  });

  test("a union of a boolean and a record: its name, each variant's value in Python", () => {
    expect(tsType(api, 'Option<Halo>')).toBe('Halo | undefined');
    expect(pyType(api, 'Halo')).toBe('bool | dict[str, Any]');
  });

  test('a callback the page gives: its type by name, an abort signal as the page has it', () => {
    expect(tsType(api, 'Option<PinFiles>')).toBe('PinFiles | undefined');
    expect(tsType(api, 'AbortSignal')).toBe('AbortSignal');
  });
});

describe('patterns', () => {
  test('a feature layer: its dependencies, its style, its creation options, its engine calls', () => {
    const [dots] = model.featureLayers;

    expect(dots?.kind).toBe('dots');
    expect(dots?.deps).toEqual([{ name: 'map', type: 'GeoMap' }]);
    expect(dots?.base?.name).toBe('BaseStyle');
    expect(dots?.creation.map((f) => f.name)).toEqual(['lifted']);
    expect(dots?.add.params.map((p) => p.name)).toEqual(['points', 'feature', 'feature_count']);
  });

  test('a setting: its setter, its getter where it has one', () => {
    expect(model.settings.map((s) => [s.setter, s.getter])).toEqual([
      ['setMaxTilt', 'getMaxTilt'],
      ['setInk', undefined],
    ]);
  });

  test('a preset taking a value: its parameter, an option of its name passed on, a converter making another', () => {
    const indexed = model.mapLayers[0]?.presets.find((p) => p.name === 'indexedPins');

    expect(indexed?.params).toEqual([{ name: 'url', type: 'string' }]);
    expect(indexed?.values.map((v) => [v.name, v.value])).toEqual([
      ['url', 'url'],
      ['files', 'filesOfIndex(url)'],
      ['size', '32'],
    ]);
    expect(indexed?.converters).toEqual(['filesOfIndex']);
  });

  test("a flattened struct's fields: options its presets name, the struct extended partly", () => {
    const pins = model.mapLayers[0];
    const big = pins?.presets.find((p) => p.name === 'bigPins');
    const written = typescript.outputs({ api, config, options: {} }).find((o) => o.path.endsWith('pins.api.ts'));

    expect(big?.values.map((v) => [v.name, v.value])).toContainEqual(['tint', "'red'"]);
    expect(written?.text).toContain('export interface PinOptions extends Partial<PinLook>, Placement {');
    expect(written?.text).not.toContain('look?:');
  });

  test('an option of the creation with a converter: passed to the engine as it makes it', () => {
    expect(model.mapLayers[0]?.creation).toEqual([
      { name: 'url', convert: undefined },
      { name: 'inverse', convert: 'pageInverse' },
    ]);
  });

  test('a map layer without a base or a converter: no import of its converters', () => {
    const bare = structuredClone(api);
    const pins = bare.items.find((item) => item.name === 'PinLayer');
    const options = bare.items.find((item) => item.name === 'PinOptions');

    if (pins) pins.methods = (pins.methods ?? []).filter((m) => m.api.adds);
    options?.fields?.forEach((f) => {
      delete f.api.convert;
    });
    bare.items = bare.items.filter((item) => !item.api.preset);

    const written = typescript.outputs({ api: bare, config, options: {} }).find((o) => o.path.endsWith('pins.api.ts'));

    expect(written?.text).not.toContain("from './pin-numbers.ts'");
  });

  test('a union whose variant carries two values: not a type', () => {
    const broken = structuredClone(api);
    const halo = broken.items.find((item) => item.name === 'Halo');

    halo?.variants?.[1]?.fields?.push({ name: '1', type: 'f64', doc: '', api: {} });

    expect(() => typescript.outputs({ api: broken, config, options: {} })).toThrow(
      'needs its type (`ts`) or one value',
    );
  });

  test('an engine call the declarations name and the engine does not have', () => {
    const { setDots: _, ...calls } = api.calls;
    const broken: Api = { ...api, calls };

    expect(() => modelOf(broken)).toThrow('no engine call setDots');
  });
});

test('a region replaced between its markers, the rest kept', () => {
  const file = 'a\n  // <api:x> made\n  old\n  // </api:x>\nb\n';

  expect(region(file, 'x', '  new', '//')).toBe('a\n  // <api:x> made\n  new\n  // </api:x>\nb\n');
  expect(() => region(file, 'y', '', '//')).toThrow('no region');
});

/** The configuration the targets get: isard's targets read only its `[imports]` */
const config: Config = {
  root: fixtures,
  extractor: [],
  api: 'api.json',
  converters: undefined,
  wasm: undefined,
  extract: {},
  types: {},
  format: {},
  targets: {},
  inputs: [],
  cache: '',
  accessors: 'methods',
  imports: {
    GeoMap: 'packages/typescript/src/map.ts',
    VectorTiles: 'packages/typescript/src/cartography/vectortiles.ts',
  },
};

test('a dependency whose type is not in [imports]', () => {
  expect(() => typescript.outputs({ api, config: { ...config, imports: {} }, options: {} })).toThrow(
    'the dependency type GeoMap is not in',
  );
});

test("Python's handle method of a map method that returns a value takes its values by position", () => {
  const returning = structuredClone(api);
  const camera = returning.items.find((item) => item.kind === 'class' && item.api.map_methods);
  const getter = camera?.methods?.find((m) => m.name === 'get_camera');

  getter?.params?.push({ name: 'at', type: 'f64', api: {} });

  const [written] = python.outputs({ api: returning, config, options: {} });

  expect(written?.text).toContain(
    'def get_camera(self: _Map, at: Any, *, then: Callable[[Any], None] | None = None) -> JsObject:',
  );
  expect(written?.text).toContain('return self._invoke("map", "getCamera", (at,), {"then": then})');
});

/** A target's outputs as one text: each path (and region) before its text */
const shown = (target: Target): string =>
  target
    .outputs({ api, config, options: {} })
    .map((o) => `── ${o.path}${o.region ? ` <${o.region}>` : ''}\n${o.text}\n`)
    .join('\n');

describe.each([typescript, react, element, python])('target', (target) => {
  test(`${target.name} writes what it wrote`, () => {
    const path = join(fixtures, `${target.name}.expected`);
    const text = shown(target);

    if (process.env.UPDATE) writeFileSync(path, text);
    expect(text).toBe(readFileSync(path, 'utf8'));
  });
});
