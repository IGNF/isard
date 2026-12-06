/** isard's plugins of wasm-facade: its names and types per language, its patterns, and each of its targets' output for a
 * small API (`fixtures/api.json` → `fixtures/<target>.expected`; `UPDATE=1 bun test scripts/build/api` writes them
 * again); and each `keywords` struct (Python's option keywords) against the engine's TypeScript interface of the same
 * name */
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
    expect(() => tsType(api, 'HashMap<u8, u8>')).toThrow('no TypeScript');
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

/** The TypeScript interfaces the engine declares for the page (its `typescript_custom_section`s, the wasm's d.ts): each
 * one's own field names and the interfaces it extends */
const engineInterfaces = (): Map<string, { fields: string[]; extends: string[] }> => {
  const root = join(import.meta.dir, '../../..');
  const interfaces = new Map<string, { fields: string[]; extends: string[] }>();

  for (const file of new Bun.Glob('legacy/crates/renderers/wgpu/src/**/*.rs').scanSync(root)) {
    const source = readFileSync(join(root, file), 'utf8');

    for (const [, name, parents, body] of source.matchAll(
      /export interface (\w+)(?:\s+extends\s+([\w, ]+))?\s*\{(.*?)\n\}/gs,
    )) {
      const fields = [...(body ?? '').matchAll(/^ {2}(\w+)\??:/gm)].map((m) => m[1] ?? '');

      interfaces.set(name ?? '', {
        fields,
        extends: (parents ?? '')
          .split(',')
          .map((p) => p.trim())
          .filter(Boolean),
      });
    }
  }

  return interfaces;
};

describe("Python's option keywords", () => {
  const isard: Api = checkedApi(JSON.parse(readFileSync(join(import.meta.dir, '../api.json'), 'utf8')));
  const interfaces = engineInterfaces();
  const structs = isard.items.filter((item) => item.kind === 'struct');
  /** A struct's field names in camelCase, its flattened structs' included (Python's keywords, `python = false` too) */
  const rustFields = (name: string): string[] =>
    (structs.find((s) => s.name === name)?.fields ?? []).flatMap((f) =>
      f.api.flatten ? rustFields(f.type) : [camel(f.name)],
    );
  /** An interface's field names, those it extends included */
  const tsFields = (name: string): string[] => {
    const declared = interfaces.get(name);

    return declared ? [...declared.extends.flatMap(tsFields), ...declared.fields] : [];
  };
  const keywords = structs.filter((s) => s.api.keywords);

  test('there are option structs to check', () => expect(keywords.length).toBeGreaterThan(0));

  test.each(keywords.map((s) => s.name))('%s has the fields of the TypeScript interface of the same name', (name) => {
    expect(
      interfaces.has(name),
      `no TypeScript interface ${name} declared by the engine for the keywords struct ${name}`,
    ).toBe(true);

    const rust = new Set(rustFields(name));
    const ts = new Set(tsFields(name));
    const onlyRust = [...rust].filter((f) => !ts.has(f));
    const onlyTs = [...ts].filter((f) => !rust.has(f));

    expect(
      [...onlyRust, ...onlyTs],
      `the keywords struct ${name} (Python's keywords) and the TypeScript interface ${name} differ: only in Rust [${onlyRust.join(', ')}], only in TypeScript [${onlyTs.join(', ')}]`,
    ).toEqual([]);
  });
});
