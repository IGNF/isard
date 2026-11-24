/**
 * The public API written from its Rust declarations (`scripts/build/api.json`, made by `isard api` from the
 * workspace's `isard_api` attributes, wherever they are): for each layer family declared, the TypeScript of its options, defaults and layer
 * classes (`packages/typescript/src/data/<family>.api.ts`), the map's methods adding them (a region of `map.ts`), its
 * React components (`packages/typescript/src/react/<family>.api.tsx`) and its Python methods (a region of
 * `_map.py`). The generated code calls the SDK's hand-written host (the feature layers' base `FeatureLayer`, the
 * converters `engineArrays`) by name. `--check` fails if a file is not the one the declarations make (the lint).
 *
 *   bun scripts/build/api.ts            rust → api.json → TypeScript, React, Python
 *   bun scripts/build/api.ts --check    the same, compared
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { $ } from 'bun';

const root = join(import.meta.dir, '../..');
const check = process.argv.includes('--check');

interface Attributes {
  [key: string]: string | number | boolean | undefined;
}
interface Field {
  name: string;
  type: string;
  doc: string;
  api: Attributes;
}
interface Declared {
  kind: 'struct' | 'enum';
  name: string;
  doc: string;
  api: Attributes;
  fields?: Field[];
  variants?: { name: string; doc: string }[];
}
interface EngineCall {
  doc: string;
  params: { name: string; type: string }[];
}
interface Api {
  items: Declared[];
  engine: Record<string, EngineCall>;
}

const HEADER = 'Made by `bun run api` from the Rust declarations (scripts/build/api.json): not to edit';

// ── The declarations

/** `api.json` made again from the Rust (`isard api`), then read */
const readApi = async (): Promise<Api> => {
  await $`cargo run -q -p isard-tools -- api ${check ? ['--check'] : []}`.cwd(root).quiet();

  return JSON.parse(readFileSync(join(import.meta.dir, 'api.json'), 'utf8')) as Api;
};

const camel = (name: string): string => name.replace(/_([a-z])/g, (_, c: string) => c.toUpperCase());
const lowerFirst = (name: string): string => name.charAt(0).toLowerCase() + name.slice(1);
const str = (value: Attributes[string]): string | undefined => (typeof value === 'string' ? value : undefined);

/** No line: an item without documentation (left out when the lines are joined) */
const NONE = '\u0000';

/** A doc comment at `indent` spaces, lines kept */
const tsDoc = (doc: string, indent = ''): string => {
  if (!doc) return NONE;

  const lines = doc.split('\n');

  if (lines.length === 1) return `${indent}/** ${lines[0]} */`;

  return `${indent}/** ${lines.join(`\n${indent} * `)} */`;
};

// ── Types: Rust's as TypeScript says them

const tsType = (api: Api, rust: string): string => {
  const option = /^Option<(.*)>$/.exec(rust);

  if (option?.[1]) return `${tsType(api, option[1])} | undefined`;

  const styled = /^Styled<(.*)>$/.exec(rust);

  if (styled?.[1]) return `Styled<${tsType(api, styled[1])}, P>`;
  if (rust === 'Color' || rust === 'String') return 'string';
  if (rust === 'Size') return 'Size';
  if (rust === 'f64' || rust === 'f32' || rust === 'u32') return 'number';
  if (rust === 'bool') return 'boolean';

  const declared = api.items.find((item) => item.name === rust && item.kind === 'enum');

  if (declared?.variants && declared.api.rename_all === 'lowercase') {
    return declared.variants.map((v) => `'${v.name.toLowerCase()}'`).join(' | ');
  }
  throw new Error(`api: no TypeScript for the Rust type ${rust}`);
};

const fieldType = (api: Api, field: Field): string => str(field.api.ts) ?? tsType(api, field.type);

const struct = (api: Api, name: string): Declared => {
  const found = api.items.find((item) => item.name === name && item.kind === 'struct');

  if (!found?.fields) throw new Error(`api: no declared struct ${name}`);

  return found;
};

/** A style's own fields and the struct it takes the others from (`flatten`) */
const styleParts = (api: Api, style: Declared): { base: Declared | undefined; own: Field[] } => {
  const flat = style.fields?.find((f) => f.api.flatten);

  return {
    base: flat ? struct(api, flat.type) : undefined,
    own: (style.fields ?? []).filter((f) => !f.api.flatten),
  };
};

// ── The families: an options struct declaring a layer (its `layer`, `method`, `style`)

interface Family {
  options: Declared;
  style: Declared;
  layer: string;
  method: string;
  kind: string;
  rows: string;
  add: EngineCall & { name: string };
  set: EngineCall & { name: string };
}

const families = (api: Api): Family[] =>
  api.items
    .filter((item) => item.kind === 'struct' && item.api.layer)
    .map((options) => {
      const method = String(options.api.method);
      const call = (key: string) => {
        const name = String(options.api[key]);
        const found = api.engine[name];

        if (!found) throw new Error(`api: ${options.name}'s ${key}: no engine call ${name}`);

        return { name, ...found };
      };

      return {
        options,
        style: struct(api, String(options.api.style)),
        layer: String(options.api.layer),
        method,
        kind: lowerFirst(method.replace(/^add/, '')),
        rows: String(options.api.rows),
        add: call('engine_add'),
        set: call('engine_set'),
      };
    });

/** An engine call's arguments bound by name: `id`, the feature count, the rows converter's arrays (`a.<name>`) */
const engineArgs = (call: EngineCall): string =>
  call.params
    .map(({ name }) => {
      if (name === 'id') return 'id';
      if (name === 'feature_count') return 'this.rows.length';

      return `a.${camel(name)}`;
    })
    .join(', ');

/** A field's value as the engine call it names takes it (its `convert`) */
const converted = (field: Field): string => {
  const value = `this.style.${camel(field.name)}`;
  const convert = str(field.api.convert);

  if (!convert) return value;
  if (convert.startsWith('is:')) return `${value} === '${convert.slice(3)}'`;

  return `...convertValue.${convert}(${value})`;
};

// ── TypeScript

const typescript = (api: Api, list: Family[]): string => {
  const bases = [...new Set(list.map((f) => styleParts(api, f.style).base).filter((b) => b !== undefined))];
  const out: string[] = [
    `// ${HEADER}`,
    '/** The feature layers declared in Rust: their styles and options, their defaults, their layers */',
    '',
    "import type { FeatureTime, LayerHost, Placement } from '../types.ts';",
    "import type { Ramp } from '../util/color.ts';",
    "import type { Properties } from '../util/geojson.ts';",
    "import type { Engine } from '../wasm/isard_webgpu.js';",
    'import {',
    '  convertValue,',
    '  engineArrays,',
    '  evaluate,',
    '  FeatureLayer,',
    '  type FeatureLayerData,',
    '  type FeatureLayerRows,',
    '  type Filter,',
    '  perFeature,',
    '  rowsOf,',
    '  type Size,',
    '  type Styled,',
    "} from './features.ts';",
    '',
  ];

  bases.forEach((base) => {
    out.push(tsDoc(base.doc), `export interface ${base.name}<P = Properties> {`);
    base.fields?.forEach((field) => {
      out.push(tsDoc(field.doc, '  '), `  ${camel(field.name)}: ${fieldType(api, field)};`);
    });
    out.push('}', '');

    const defaults = str(base.api.defaults);

    if (defaults) {
      out.push(tsDoc(base.doc), `export const ${defaults} = {`);
      base.fields?.forEach((field) => {
        out.push(`  ${camel(field.name)}: ${field.api.default},`);
      });
      out.push(`} satisfies ${base.name};`, '');
    }
  });

  list.forEach((family) => {
    const { base, own } = styleParts(api, family.style);
    const extendsBase = base ? ` extends ${base.name}<P>` : '';

    out.push(tsDoc(family.style.doc), `export interface ${family.style.name}<P = Properties>${extendsBase} {`);
    own.forEach((field) => {
      out.push(tsDoc(field.doc, '  '), `  ${camel(field.name)}: ${fieldType(api, field)};`);
    });
    out.push('}', '');

    out.push(
      tsDoc(family.options.doc),
      `export interface ${family.options.name}<P = Properties> extends Partial<${family.style.name}<P>>, Placement {`,
    );
    family.options.fields?.forEach((field) => {
      const optional = field.api.option ? '?' : '';
      const type = field.api.option ? fieldType(api, field).replace(/ \| undefined$/, '') : fieldType(api, field);

      out.push(tsDoc(field.doc, '  '), `  ${camel(field.name)}${optional}: ${type};`);
    });
    out.push('}', '');
  });

  list.forEach((family) => {
    const { base, own } = styleParts(api, family.style);
    const name = lowerFirst(family.style.name);
    const spread = base && str(base.api.defaults) ? `...${str(base.api.defaults)}, ` : '';
    const defaults = own.map((f) => `${camel(f.name)}: ${f.api.default}`).join(', ');

    out.push(
      `/** ${family.options.name} as the layer's style: its defaults, then the options given */`,
      `export const ${name} = <P>(options: ${family.options.name}<P>): ${family.style.name}<P> => {`,
      '  const { data: _, before: __, ...rest } = options;',
      '',
      `  return { ${spread}${defaults}, ...rest };`,
      '};',
      '',
    );
  });

  list.forEach((family) => {
    out.push(...layerClass(api, family));
  });

  out.push(...bindings(list));

  return out.filter((line) => line !== NONE).join('\n');
};

/** A family's layer: its geometry read and sent to the engine, its features' style, the engine calls of its fields */
const layerClass = (api: Api, family: Family): string[] => {
  const { own } = styleParts(api, family.style);
  const creation = (family.options.fields ?? []).filter((f) => f.api.option);
  const slotted = own.filter((f) => typeof f.api.slot === 'number');
  const bySlot = [0, 1, 2, 3].map((slot) => slotted.find((f) => f.api.slot === slot));
  const slotValue = (field: Field | undefined, slot: number): string => {
    if (field) return `evaluate(${camel(field.name)}, properties, index)`;

    return slot < 2 ? "'#000'" : '0';
  };
  const names = slotted.map((f) => camel(f.name)).join(', ');
  const calls = own.filter((f) => str(f.api.engine));
  const options = creation.length
    ? `{ ${creation.map((f) => `${camel(f.name)}?: ${fieldType(api, f)}`).join('; ')} }`
    : undefined;
  const extra = calls.length
    ? [
        '  /** @internal */',
        '  protected applyExtra(engine: Engine, id: number): void {',
        ...calls.map((f) => `    engine.${str(f.api.engine)}(id, ${converted(f)});`),
        '  }',
      ]
    : ['  protected applyExtra(): void {}'];
  const construct = options
    ? [
        `  /** @internal \`${creation.map((f) => camel(f.name)).join('`, `')}\`: ${family.options.name}'s */`,
        '  constructor(',
        '    map: LayerHost,',
        '    data: FeatureLayerData<P>,',
        `    style: ${family.style.name}<P>,`,
        `    private readonly options: ${options} = {},`,
        '  ) {',
        '    super(map, data, style);',
        '  }',
        '',
      ]
    : [];
  const arrays = `engineArrays.${family.rows}(this.rows${options ? ', this.options' : ''})`;

  return [
    tsDoc(family.options.doc),
    `export class ${family.layer}<P = Properties> extends FeatureLayer<P, ${family.style.name}<P>> {`,
    ...construct,
    '  /** @internal */',
    '  protected read(data: FeatureLayerData<P>): FeatureLayerRows<P> {',
    `    return rowsOf(data, '${family.rows}');`,
    '  }',
    '',
    '  /** @internal */',
    '  protected add(engine: Engine): number {',
    `    const a = ${arrays};`,
    '',
    `    return engine.${family.add.name}(${engineArgs(family.add)});`,
    '  }',
    '',
    '  /** @internal */',
    '  protected upload(engine: Engine, id: number): void {',
    `    const a = ${arrays};`,
    '',
    `    engine.${family.set.name}(${engineArgs(family.set)});`,
    '  }',
    '',
    '  protected featureStyle(properties: P, index: number): [string, string, Size, Size] {',
    `    const { ${names} } = this.style;`,
    '',
    `    return [${bySlot.map((f, slot) => slotValue(f, slot)).join(', ')}];`,
    '  }',
    '',
    '  protected styledPerFeature(): boolean {',
    `    const { ${names} } = this.style;`,
    '',
    `    return perFeature(${names});`,
    '  }',
    '',
    ...extra,
    '}',
    '',
  ];
};

/** What the bindings and the descriptions need of the families: their specs, handles, `map.add`'s dispatch, the keys
 * of a change */
const bindings = (list: Family[]): string[] => [
  "/** The declared feature layers' descriptions (`map.add`'s `{ type, …options }`) */",
  'export type FeatureLayerSpec<P = Properties> =',
  ...list.map((f) => `  | ({ type: '${f.kind}' } & ${f.options.name}<P>)`),
  '  ;',
  '',
  '/** The handle of a declared feature layer, by its type */',
  'export interface FeatureLayerHandles<P = Properties> {',
  ...list.map((f) => `  ${f.kind}: ${f.layer}<P>;`),
  '}',
  '',
  "/** The declared feature layers' types */",
  `export const FEATURE_LAYER_TYPES = [${list.map((f) => `'${f.kind}'`).join(', ')}] as const;`,
  '',
  "/** What a binding changes of a declared feature layer: every style key, the creation's keys (made anew), the layer's own setters' */",
  'export const FEATURE_LAYER_KEYS = {',
  ...list.map((f) => {
    const creation = (f.options.fields ?? []).filter((x) => x.api.option).map((x) => `'${camel(x.name)}'`);

    return `  ${f.kind}: { style: 'all', creation: [${creation.join(', ')}], own: ['data', 'filter', 'values'] },`;
  }),
  '} as const;',
  '',
  '/** The map these layers are added to: its methods of the declared families */',
  `interface FeatureLayerMap { ${list.map((f) => `${f.method}<P>(options: ${f.options.name}<P>): ${f.layer}<P>;`).join(' ')} }`,
  '',
  '/** Adds a declared feature layer by its description; undefined for another type */',
  'export const addFeatureLayer = <P>(map: FeatureLayerMap, spec: { type: string }): FeatureLayer<P, never> | undefined => {',
  '  const typed = spec as FeatureLayerSpec<P>;',
  '',
  '  switch (typed.type) {',
  ...list.flatMap((f) => [`    case '${f.kind}':`, `      return map.${f.method}<P>(typed) as never;`]),
  '    default:',
  '      return undefined;',
  '  }',
  '};',
  '',
];

/** GeoMap's methods of the families: the region between `// <api:features>` and `// </api:features>` of map.ts */
const mapMethods = (list: Family[]): string =>
  list
    .map((family) => {
      const creation = (family.options.fields ?? []).filter((f) => f.api.option);
      const options = creation.length
        ? `, { ${creation.map((f) => `${camel(f.name)}: options.${camel(f.name)}`).join(', ')} }`
        : '';

      return [
        tsDoc(family.options.doc, '  '),
        `  ${family.method}<P = Record<string, unknown>>(options: ${family.options.name}<P>): ${family.layer}<P> {`,
        `    return this.place(new ${family.layer}<P>(this, options.data, ${lowerFirst(family.style.name)}(options)${options}), options.before);`,
        '  }',
      ].join('\n');
    })
    .join('\n\n');

// ── React: a component per family, `<Layer type="…">` typed for it

const react = (list: Family[]): string =>
  [
    `// ${HEADER}`,
    '/** The declared feature layers as components: `<Circles data={…} color="…" />` is `<Layer type="circles" …>` */',
    '',
    "import type { ReactNode } from 'react';",
    "import { Layer, type LayerProps } from './Layer.tsx';",
    '',
    ...list.flatMap((family) => [
      tsDoc(`${family.options.doc} (\`<Layer type="${family.kind}">\`)`),
      `export const ${family.layer.replace(/Layer$/, 's').replace(/ss$/, 's')} = <P = Record<string, unknown>>(`,
      `  props: Omit<LayerProps<P, '${family.kind}'>, 'type'>,`,
      `): ReactNode => <Layer<P, '${family.kind}'> {...(props as LayerProps<P, '${family.kind}'>)} type="${family.kind}" />;`,
      '',
    ]),
  ].join('\n');

// ── Python: `add_<kind>` with the style's keywords, the region between `# <api:features>` and `# </api:features>`

const snake = (name: string): string => name.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);

/** A Rust type as a Python hint: what a notebook gives (an expression of `prop(…)` where a value is styled) */
const pyType = (api: Api, rust: string): string => {
  const option = /^Option<(.*)>$/.exec(rust);

  if (option?.[1]) return pyType(api, option[1]);

  const styled = /^Styled<(.*)>$/.exec(rust);

  if (styled?.[1]) return `${pyType(api, styled[1])} | dict[str, Any] | list[Any]`;
  if (rust === 'Color' || rust === 'String') return 'str';
  if (rust === 'Size') return 'float | list[tuple[float, float]]';
  if (rust === 'f64' || rust === 'f32' || rust === 'u32') return 'float';
  if (rust === 'bool') return 'bool';

  const declared = api.items.find((item) => item.name === rust && item.kind === 'enum');

  if (declared?.variants) return `Literal[${declared.variants.map((v) => `"${v.name.toLowerCase()}"`).join(', ')}]`;

  return 'Any';
};

/** Words wrapped at `width` columns, each line after the first indented by `indent` */
const wrap = (text: string, width: number, indent: string): string[] =>
  text.split(' ').reduce<string[]>((lines, word) => {
    const last = lines.at(-1);

    if (last !== undefined && last.length + word.length + 1 <= width) lines[lines.length - 1] = `${last} ${word}`;
    else lines.push(lines.length === 0 ? word : `${indent}${word}`);

    return lines;
  }, []);

const python = (api: Api, list: Family[]): string =>
  list
    .map((family) => {
      const { base, own } = styleParts(api, family.style);
      const fields = [...own, ...(base?.fields ?? []), ...(family.options.fields ?? []).filter((f) => f.api.option)];
      const params = fields.map((f) => `        ${f.name}: ${pyType(api, f.type)} | None = None,`);
      const docs = fields.flatMap((f) =>
        wrap(`${f.name}: ${f.doc.split('\n').join(' ').replace(/"/g, "'")}`, 110, '    ').map(
          (line) => `        ${line}`,
        ),
      );
      const name = `add_${snake(family.kind)}`;

      return [
        `    def ${name}(`,
        '        self,',
        '        data: Any,',
        '        *,',
        ...params,
        '        **more: Any,',
        '    ) -> str:',
        ...wrap(`"""${family.options.doc.split('\n').join(' ')}`, 110, '        ').map((line, i) =>
          i === 0 ? `        ${line}` : line,
        ),
        '',
        ...docs,
        '        """',
        `        given = {${fields.map((f) => `"${f.name}": ${f.name}`).join(', ')}}`,
        '        style = {key: value for key, value in given.items() if value is not None}',
        `        return self.add("${family.kind}", data, **style, **more)`,
      ].join('\n');
    })
    .join('\n\n');

// ── Writing: each file formatted as the lint has it, then written or compared

const biome = async (path: string, text: string): Promise<string> => {
  const formatted = await $`bunx biome format --stdin-file-path=${path} < ${new Response(text)}`.cwd(root).quiet();

  return formatted.text();
};

const ruff = async (text: string): Promise<string> => {
  const formatted =
    await $`uv --directory packages/python run ruff format --stdin-filename _map.py - < ${new Response(text)}`
      .cwd(root)
      .quiet();

  return formatted.text();
};

/** `text` between the two marker lines of `file` (kept), the rest of the file as it is */
const region = (file: string, open: string, close: string, text: string): string => {
  const start = file.indexOf(open);
  const end = file.indexOf(close);

  if (start < 0 || end < start) throw new Error(`api: no region ${open} … ${close}`);

  const head = file.slice(0, file.indexOf('\n', start) + 1);
  const tail = file.slice(file.lastIndexOf('\n', end));

  return `${head}${text}${tail}`;
};

const stale: string[] = [];

const put = (path: string, text: string) => {
  const full = join(root, path);
  const current = readFileSync(full, { encoding: 'utf8', flag: 'a+' });

  if (current === text) return;
  if (check) stale.push(path);
  else writeFileSync(full, text);
};

const api = await readApi();
const list = families(api);

put('packages/typescript/src/data/features.api.ts', await biome('features.api.ts', typescript(api, list)));
put('packages/typescript/src/react/features.api.tsx', await biome('features.api.tsx', react(list)));

const mapPath = 'packages/typescript/src/map.ts';
const mapTs = region(
  readFileSync(join(root, mapPath), 'utf8'),
  '// <api:features>',
  '// </api:features>',
  mapMethods(list),
);

put(mapPath, await biome('map.ts', mapTs));

const pyPath = 'packages/python/src/isard_map/_map.py';
const py = region(readFileSync(join(root, pyPath), 'utf8'), '# <api:features>', '# </api:features>', python(api, list));

put(pyPath, await ruff(py));

if (stale.length > 0) {
  console.error(`Not the files the declarations make (bun run api):\n  ${stale.join('\n  ')}`);
  process.exit(1);
}
console.log(`${list.length} layer families: ${list.map((f) => f.method).join(', ')}${check ? ', as declared' : ''}`);
