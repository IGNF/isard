/** isard's plugins of wasm-facade: its names and types per language, its patterns, and each of its targets' output for a
 * small API (`fixtures/api.json` → `fixtures/<target>.expected`; `UPDATE=1 bun test scripts/build/api` writes them
 * again) */
import { describe, expect, test } from 'bun:test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { type Api, type Config, checkedApi, type Target } from 'wasm-facade';
import { camel, kebab, pyDoc, pyType, snake, tsType } from './model.ts';
import { modelOf } from './patterns.ts';
import { element } from './targets/element.ts';
import { embeddedModules } from './targets/embedded.ts';
import { entryFile, indexFile, publicNames } from './targets/index.ts';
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

  test("a feature layer over a base of its own: its own settings, the methods setting one of their fields, the others its base's", () => {
    const marks = model.featureLayers.find((f) => f.kind === 'marks');

    expect(marks?.settings.map((s) => [s.setter, s.getter, s.send])).toEqual([['setStyle', 'getStyle', 'sendStyle']]);
    expect(marks?.parts.map((p) => [p.name, p.setter])).toEqual([['setVisible', 'setStyle']]);
    expect(marks?.calls.map((c) => [c.name, c.send])).toEqual([['setData', 'replaceData']]);
  });

  test('a setting: its setter, its getter where it has one', () => {
    expect(model.settings.map((s) => [s.setter, s.getter])).toEqual([
      ['setMaxTilt', 'getMaxTilt'],
      ['setInk', undefined],
    ]);
  });

  test("a map layer in a map's description: its type, its options a setting of its own sets", () => {
    const pins = model.mapLayers.find((l) => l.name === 'PinLayer');
    const options = new Set((pins?.options.fields ?? []).map((f) => camel(f.name)));

    expect(pins?.description?.type).toBe('pins');
    expect(pins?.description?.own.every((o) => options.has(o.key))).toBe(true);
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
    const written = typescript.outputs({ api, config, options: {} }).find((o) => o.path.endsWith('pins.ts'));

    expect(big?.values.map((v) => [v.name, v.value])).toContainEqual(['tint', "'red'"]);
    expect(written?.text).toContain('export interface PinOptions extends Optional<PinLook>, Placement {');
    expect(written?.text).not.toContain('look?:');
  });

  test("a merged setting without a default: each field the option of its name, or the field's default", () => {
    const styled = structuredClone(api);
    const pins = styled.items.find((item) => item.name === 'PinLayer');
    const tint = styled.items.find((item) => item.name === 'PinLook')?.fields?.[0];
    const size = pins?.methods?.find((m) => m.name === 'set_size');

    // Its setting made into the style's: an option of the creation then
    styled.items
      .find((item) => item.name === 'PinOptions')
      ?.fields?.filter((f) => f.name === 'size')
      .forEach((f) => {
        f.api.option = true;
      });
    if (!size || !tint) throw new Error('the fixture has no set_size or no tint');

    size.api = { setting: 'look', merge: true, engine: 'setPinLook' };
    size.params = [{ name: 'look', type: 'PinLook', api: {} }];
    tint.api.default = "'red'";

    const look = modelOf(styled).mapLayers[0]?.settings.find((s) => s.name === 'look');

    expect(look?.default).toBe("{ tint: options.tint ?? 'red' }");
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
      // Read by its settings, taken out above: an option of its creation then
      f.api.option = true;
    });
    bare.items = bare.items.filter((item) => !item.api.preset);

    const written = typescript.outputs({ api: bare, config, options: {} }).find((o) => o.path.endsWith('pins.ts'));

    expect(written?.text).not.toContain('pin-numbers.ts');
  });

  test('a group of feature layers: its options, its layers added with their ready-made options, setData and remove', () => {
    const grouped = structuredClone(api);
    const value = (name: string, written: string) => ({ name, type: 'Page', doc: '', api: { value: written } });

    grouped.items.push(
      {
        kind: 'struct',
        name: 'PlanOptions',
        doc: 'What `addPlan` takes beside the plan',
        api: { group_options: true },
        fields: [{ name: 'line_width', type: 'f64', doc: 'CSS pixels', api: { default: '2' } }],
      },
      {
        kind: 'struct',
        name: 'PlanLines',
        doc: '',
        api: { layer_preset: true },
        fields: [value('data', 'plan.lines'), value('width', 'lineWidth'), value('dash', 'prepared.dash')],
      },
      {
        kind: 'class',
        name: 'Plan',
        doc: 'A plan on the map',
        api: {
          class: true,
          layer_group: 'addPlan',
          data: 'plan: PlanData',
          options: 'PlanOptions',
          prepare: 'planDashes',
          converters: 'defense/plan.ts',
          host: 'addImage',
          file: 'defense/plan.ts',
        },
        methods: [
          {
            name: 'lines',
            export: 'lines',
            async: false,
            flags: [],
            returns: null,
            doc: 'Its lines',
            api: { layer: 'LineLayer<PlanProperties>', method: 'addLines', preset: 'PlanLines' },
            params: [],
          },
        ],
      },
    );

    const written = typescript.outputs({ api: grouped, config, options: {} }).find((o) => o.path.endsWith('plan.ts'));
    const text = (written?.text ?? '').replace(/\s+/g, ' ');

    expect(text).toContain("from '../../defense/plan.ts'");
    expect(text).toContain('export interface PlanOptions { /** CSS pixels */ lineWidth?: number; }');
    expect(text).toContain('readonly lines: LineLayer<PlanProperties>;');
    expect(text).toContain(
      "export const addPlan = (map: Pick<GeoMap, 'addLines' | 'addImage'>, plan: PlanData, options: PlanOptions = {}): Plan => {",
    );
    expect(text).toContain('const { lineWidth = 2 } = options;');
    expect(text).toContain('let prepared = preparing.of(plan);');
    expect(text).toContain(
      'const lines = map.addLines<PlanProperties>({ data: plan.lines, width: lineWidth, dash: prepared.dash, });',
    );
    expect(text).toContain('setData: (plan) => { prepared = preparing.of(plan); lines.setData(plan.lines); },');
    expect(text).toContain('remove: () => { lines.remove(); preparing.release(); },');
  });

  test('a union whose variant carries two values: not a type', () => {
    const broken = structuredClone(api);
    const halo = broken.items.find((item) => item.name === 'Halo');

    halo?.variants?.[1]?.fields?.push({ name: '1', type: 'f64', doc: '', api: {} });

    expect(() => typescript.outputs({ api: broken, config, options: {} })).toThrow('carries more than one value');
  });

  test("the declared types: a union of names and types, a type named as another, a host's events from two modules", () => {
    const declared = structuredClone(api);
    const none = { doc: '', api: {} };

    declared.items.push(
      {
        ...none,
        kind: 'enum',
        name: 'Zone',
        api: { union: true, rename_all: 'lowercase' },
        variants: [
          { ...none, name: 'World' },
          { ...none, name: 'Lambert93', api: { ts: "'EPSG:2154'" } },
          { ...none, name: 'Custom', fields: [{ ...none, name: '0', type: 'Pixel' }] },
        ],
      },
      { ...none, kind: 'struct', name: 'Pixel', api: { alias: '[x: number, y: number]' }, fields: [] },
      {
        ...none,
        kind: 'struct',
        name: 'Click',
        api: { interface: true },
        fields: [{ ...none, name: 'pixel', type: 'Pixel', api: { flatten: true, ts: 'Partial<Pixel>' } }],
      },
      {
        ...none,
        kind: 'enum',
        name: 'PointerEvents',
        api: { events: true, host: 'Board', name: 'BoardEvents' },
        variants: [{ ...none, name: 'Click', fields: [{ ...none, name: '0', type: 'Click' }] }],
      },
      {
        ...none,
        kind: 'enum',
        name: 'SizeEvents',
        api: { events: true, host: 'Board' },
        variants: [{ ...none, name: 'Resize', api: { ts: '{ width: number }' } }],
      },
    );

    const written = typescript
      .outputs({ api: declared, config, options: {} })
      .find((o) => o.path.endsWith('/types.ts'));
    const text = (written?.text ?? '').replace(/\s+/g, ' ');

    expect(text).toContain("export type Zone = 'world' | 'EPSG:2154' | Pixel;");
    expect(text).toContain('export type Pixel = [x: number, y: number];');
    expect(text).toContain('export interface Click extends Partial<Pixel> {');
    expect(text).toContain('export interface BoardEvents { click: Click; resize: { width: number }; }');
  });

  test('an engine call the declarations name and the engine does not have', () => {
    const { setDots: _, ...calls } = api.calls;
    const broken: Api = { ...api, calls };

    expect(() => modelOf(broken)).toThrow('no engine call setDots');
  });
});

test("a map method's component sets an object, its props the object's fields", () => {
  const timed = structuredClone(api);
  const time = timed.items.find((item) => item.name === 'TimeMethods')?.methods?.find((m) => m.name === 'set_time');

  if (time) time.api.component = 'Clock';
  expect(() => modelOf(timed)).toThrow('set_time: a component sets one value, an object its props are the fields of');
});

describe('a declaration nothing would read is refused', () => {
  test('a key misspelled', () => {
    const broken = structuredClone(api);
    const item = broken.items.find((i) => i.api.map_layer);

    if (item) item.api.creatoin = 'made';
    expect(() => modelOf(broken)).toThrow('no key `creatoin`');
  });

  test('a default that is not a text', () => {
    const broken = structuredClone(api);
    const setting = broken.items.flatMap((item) => item.methods ?? []).find((m) => m.api.setting);

    if (setting) setting.api.default = 2;
    expect(() => modelOf(broken)).toThrow('`default` takes a text, not 2');
  });

  test('a method of a map layer without a pattern', () => {
    const broken = structuredClone(api);
    const layer = broken.items.find((i) => i.api.map_layer);

    layer?.methods?.push({
      name: 'stats',
      export: 'stats',
      doc: '',
      params: [],
      returns: null,
      async: false,
      flags: [],
      api: {},
    });
    expect(() => modelOf(broken)).toThrow('.stats matches no pattern');
  });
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

test("a setting's engine values made by a function, without an attribute; sent again to a new engine; a parameter's default", () => {
  const changed = structuredClone(api);
  const settings = changed.items.find((item) => item.kind === 'struct' && item.api.settings);
  const ink = settings?.fields?.find((f) => f.name === 'ink');
  const camera = changed.items.find((item) => item.kind === 'class' && item.api.map_methods);
  const getter = camera?.methods?.find((m) => m.name === 'get_camera');

  if (ink) ink.api = { ...ink.api, args: 'inkValues', attribute: false };
  getter?.params?.push({ name: 'at', type: 'f64', api: { ts: 'number', py: 'float', default: '0' } });

  const outputs = (target: Target) =>
    target
      .outputs({ api: changed, config, options: {} })
      .map((o) => o.text)
      .join('\n');
  const ts = outputs(typescript);

  expect(ts).toMatch(/this\.engine\.\w+\(\.\.\.inkValues\(this\.settings\.\w+\)\);/);
  expect(ts).toContain('protected sendSettings(): void {');
  expect(ts).toContain('getCamera(at = 0)');
  expect(outputs(element)).not.toContain("'ink'");
  expect(outputs(python)).toContain('at: float = 0, *, then');
});

/** A target's outputs as one text: each path (and region) before its text */
const shown = (target: Target): string =>
  target
    .outputs({ api, config, options: {} })
    .map((o) => `── ${o.path}${o.region ? ` <${o.region}>` : ''}\n${o.text}\n`)
    .join('\n');

test("a module's function crossing as JSON: its records' optional fields, a value given as JSON, the result read", () => {
  const crossing: Api = checkedApi({
    schema: 1,
    calls: {},
    items: [
      {
        kind: 'struct',
        name: 'Packet',
        doc: 'A packet',
        api: { record: true, module: 'map', json: true, name: 'KlvPacket' },
        fields: [
          { name: 'time', type: 'f64', doc: 'Seconds', api: {} },
          { name: 'stamp', type: 'Option<f64>', doc: 'Microseconds', api: {} },
        ],
      },
      {
        kind: 'function',
        name: 'packet_after',
        export: 'packetAfter',
        doc: 'The packet after one',
        async: false,
        flags: [],
        api: { function: true, module: 'map', json: true, returns: 'KlvPacket | undefined' },
        params: [{ name: 'packet', type: '&str', api: { json: true, ts: 'KlvPacket' } }],
        returns: 'String',
      },
    ],
  });
  const written = embeddedModules
    .outputs({ api: crossing, config, options: {} })
    .map((o) => o.text)
    .join('\n');

  expect(written).toContain('export interface KlvPacket {');
  expect(written).toContain('  stamp?: number;');
  expect(written).toContain('export const packetAfter = (packet: KlvPacket): KlvPacket | undefined => {');
  expect(written).toContain(
    '  return (JSON.parse(mapWasm.packetAfter(JSON.stringify(packet))) as KlvPacket | null) ?? undefined;',
  );
});

test("a module's function taking and returning bytes: a Uint8Array in, a Uint8Array of its own buffer out", () => {
  const bytes: Api = checkedApi({
    schema: 1,
    calls: {},
    items: [
      {
        kind: 'function',
        name: 'photo_model',
        export: 'photoModel',
        doc: 'A photo as a glTF binary',
        async: false,
        flags: [],
        api: { function: true, module: 'map' },
        params: [{ name: 'image', type: '&[u8]', api: {} }],
        returns: 'Vec<u8>',
      },
    ],
  });
  const written = embeddedModules
    .outputs({ api: bytes, config, options: {} })
    .map((o) => o.text)
    .join('\n');

  expect(written).toContain('export const photoModel = (image: Uint8Array): Uint8Array<ArrayBuffer> => {');
  expect(written).toContain('  return mapWasm.photoModel(image) as Uint8Array<ArrayBuffer>;');
});

describe("a class of the page's own WGSL", () => {
  const page = structuredClone(api);
  const param = (name: string, type: string, said = {}) => ({ name, type, api: said });
  const method = { export: '', returns: null, async: false, flags: [] };
  const field = (name: string, type: string, said = {}) => ({ name, type, doc: '', api: said });

  page.calls.addPaint = { doc: '', params: ['code', 'x', 'y'].map((name) => ({ name, type: 'f64' })) };
  page.calls.addVeil = { doc: '', params: ['code', 'order'].map((name) => ({ name, type: 'f64' })) };
  page.calls.removeVeil = { doc: '', params: [{ name: 'id', type: 'u32' }] };
  page.items.push(
    {
      kind: 'struct',
      name: 'PaintOptions',
      doc: 'A paint',
      api: { options: true },
      fields: [
        field('code', 'String', { required: true }),
        field('place', '[f64; 2]', { required: true }),
        field('height', 'Option<f64>'),
        field('inks', 'Option<BTreeMap<String, f64>>'),
        field('rows', 'Option<u32>'),
        field('columns', 'Option<u32>'),
      ],
    },
    {
      kind: 'class',
      name: 'PaintLayer',
      doc: 'A paint',
      deps: [{ name: 'map', type: 'GeoMap' }],
      api: {
        map_layer: true,
        method: 'addPaint',
        description: 'paint',
        options: 'PaintOptions',
        engine_add: 'addPaint',
        creation: 'paintCreation',
        file: 'city/paint.ts',
        converters: 'city/paint.ts',
      },
      methods: [
        {
          ...method,
          name: 'set_ink',
          doc: 'An ink',
          api: { entries: 'inks', convert: 'sendInk', declared: true },
          params: [param('name', 'String'), param('ink', 'f64')],
        },
        {
          ...method,
          name: 'set_place',
          doc: 'Its place',
          api: { setting: 'place', engine: 'setPaintPlace', args: 'paintPlace', created: 'x, y' },
          params: [param('place', '[f64; 2]'), param('height', 'f64', { default: '0' })],
        },
        {
          ...method,
          name: 'set_size',
          doc: 'Its size',
          api: { setting: 'size', convert: 'sendPaintSize', fields: 'rows, columns' },
          params: [param('size', 'Page', { ts: '{ rows?: number; columns?: number }' })],
        },
        { ...method, name: 'dry', doc: 'Dries it', api: { call: 'dryPaint' }, params: [param('time', 'f64')] },
      ],
    },
    {
      kind: 'struct',
      name: 'VeilOptions',
      doc: 'A veil',
      api: { options: true },
      fields: [
        field('code', 'String', { required: true }),
        field('order', 'Option<f64>', { default: '0' }),
        field('shown', 'Option<bool>'),
      ],
    },
    {
      kind: 'class',
      name: 'Veil',
      doc: 'A veil over the map',
      api: {
        scene_object: true,
        method: 'addVeil',
        options: 'VeilOptions',
        engine_add: 'addVeil',
        engine_remove: 'removeVeil',
        file: 'map/veil.ts',
        converters: 'map/veil.ts',
        component: 'Veil',
      },
      methods: [
        {
          ...method,
          name: 'set_shown',
          doc: 'Whether it is drawn',
          api: { setting: 'shown', engine: 'setVeilShown', default: 'true' },
          params: [param('shown', 'bool')],
        },
      ],
    },
  );

  const outputs = [typescript, react].flatMap((target) =>
    target.outputs({ api: checkedApi(page), config, options: {} }),
  );
  const file = (end: string): string => outputs.find((o) => o.path.endsWith(end))?.text ?? '';

  test('its dictionaries entry by entry, a place its creation takes, a change nothing keeps', () => {
    const paint = file('city/paint.ts');

    expect(paint).toContain('setInk(name: string, ink: number): void {');
    expect(paint).toMatch(/isard: no ink .* declared for this paint layer/);
    expect(paint).toContain('engine.addPaint(this.creation.code, ...paintPlace(this.place, this.height))');
    expect(paint).toContain('setPlace(place: [number, number], height = 0): void {');
    expect(paint).toContain('this.size = { rows: options.rows, columns: options.columns };');
    expect(paint).toContain('dryPaint(this.map.engine, this.id, time)');
    // Its place is given by its creation alone
    expect(paint.match(/setPaintPlace/g)?.length).toBe(1);
  });

  test('the keys of its description its setters take: entry by entry, or several at once', () => {
    const descriptions = file('map/layer-descriptions.ts');

    expect(descriptions).toContain("inks: { each: 'setInk' }");
    expect(descriptions).toContain("height: { setter: 'setPlace', given: (spec) => [spec.place, spec.height] }");
    expect(descriptions).toContain(
      "rows: { setter: 'setSize', given: (spec) => [{ rows: spec.rows, columns: spec.columns }] }",
    );
  });

  test('a scene object: given again to a new engine, its component made anew by its creation alone', () => {
    const veil = file('map/veil.ts');

    expect(veil).toContain('this.#id = engine.addVeil(this.options.code, this.options.order ?? 0);');
    expect(veil).toContain('this.#engine?.removeVeil(this.#id);');
    expect(file('map.ts')).toContain('return this.addToScene(new Veil(this.scene, options));');
    expect(file('react/components.tsx')).toContain('}, [map, code, order]);');
    expect(file('react/components.tsx')).toContain('added?.setShown(shown);');
  });
});

describe.each([typescript, react, element, python])('target', (target) => {
  test(`${target.name} writes what it wrote`, () => {
    const path = join(fixtures, `${target.name}.expected`);
    const text = shown(target);

    if (process.env.UPDATE) writeFileSync(path, text);
    expect(text).toBe(readFileSync(path, 'utf8'));
  });
});

describe("the package's entry", () => {
  const text = [
    '/** A pin layer */',
    'export class PinLayer {}',
    '/** @internal The keys `setStyle` takes */',
    "export const PIN_KEYS = ['color'];",
    'export interface PinOptions {',
    '  color?: string;',
    '}',
    '/** Reads a file of pins */',
    'export async function readPins(): Promise<void> {}',
  ].join('\n');

  test('a generated file exports its declarations, but those said @internal and the generated base classes', () => {
    expect(publicNames(text)).toEqual([
      { name: 'PinLayer', type: false },
      { name: 'PinOptions', type: true },
      { name: 'readPins', type: false },
    ]);
    expect(
      publicNames('export abstract class PinsApi {}\nexport abstract class PinLayer {}\nexport interface Camera {}'),
    ).toEqual([
      { name: 'PinLayer', type: false },
      { name: 'Camera', type: true },
    ]);
  });

  test('another entry names what the declarations give it', () => {
    const pins = structuredClone(api);

    pins.items.push({ kind: 'function', name: 'read_pins', doc: '', api: { function: true, entry: 'formats' } });

    const entry = entryFile(pins, 'formats', [{ path: 'packages/typescript/src/generated/city/pins.ts', text }]);

    expect(entry.split('\n').filter((line) => line.startsWith('export'))).toEqual([
      "export { readPins } from './city/pins.ts';",
    ]);
  });

  test("the entry names each generated file's public names, types apart", () => {
    const entry = indexFile([
      { path: 'packages/typescript/src/generated/city/pins.ts', text },
      { path: 'packages/typescript/src/generated/element.ts', text: 'export const SETTING_NUMBERS = [];' },
      { path: 'packages/python/src/isard_map/_map_api.py', text: 'class MapApi: ...' },
    ]);

    expect(entry.split('\n').filter((line) => line.startsWith('export'))).toEqual([
      "export type { PinOptions } from './city/pins.ts';",
      "export { PinLayer, readPins } from './city/pins.ts';",
    ]);
  });
});
