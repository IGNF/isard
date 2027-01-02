/**
 * The TypeScript facade, in whole files: the feature layers' options, defaults and classes
 * (`generated/data/features.ts`), the tables of every feature layer the bindings and `map.add` use
 * (`generated/map/feature-layers.ts`), the map's methods of both patterns (`generated/map.ts`, `GeoMap`'s base), the
 * options the bindings take again (`generated/map/live-options.ts`), the map's options of the settings and the objects
 * its methods take (`generated/types.ts`) and the known vector styles from their data file
 * (`generated/cartography/vectortiles/styles.ts`), the groups of feature layers an entry point adds together
 * (`generated/defense/graphics.ts`, `generated/defense/symbols.ts`)
 */

import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { events, type HostEvents, type Output, type Target } from 'wasm-facade';
import {
  type Api,
  callbacks,
  camel,
  type Declared,
  type Field,
  fieldType,
  GENERATED,
  HEADER,
  importsFrom,
  isTypedUnion,
  joined,
  kebab,
  lowerFirst,
  namedUnions,
  relativeImport,
  text,
  tsDoc,
  tsType,
  upperFirst,
  variantsOf,
} from '../model.ts';
import {
  type FeatureLayer,
  type FeatureLayerMethods,
  type GroupLayer,
  type Interface,
  type LayerCall,
  type LayerClass,
  type LayerCreation,
  type LayerEntries,
  type LayerGroup,
  type LayerKeyed,
  type LayerQuery,
  type LayerSetting,
  type LayerWait,
  type MapLayer,
  type MapLayerPreset,
  type MapMethod,
  type Model,
  modelOf,
  type OwnKey,
  optionFields,
  type SceneObject,
  type Setting,
} from '../patterns.ts';

const FEATURES = `${GENERATED}/data/features.ts`;
/** The tables across the trades' feature layers (data's, city's): the map's, so that no trade imports another */
const FEATURE_TABLES = `${GENERATED}/map/feature-layers.ts`;
const MAP = `${GENERATED}/map.ts`;
const VECTORS = `${GENERATED}/cartography/vectors.ts`;
const STYLES = `${GENERATED}/cartography/vectortiles/styles.ts`;

/** The vector styles isard knows by name and their credits, written once (`inputs` of wasm-facade.toml) */
const KNOWN_STYLES = 'crates/domain/layers/data/vector-styles.json';

// ── Feature layers

/** An engine call's arguments bound by name: `id`, the feature count, the rows converter's arrays (`a.<name>`) */
const engineArgs = (params: { name: string }[]): string =>
  params
    .map(({ name }) => {
      if (name === 'id') return 'id';
      if (name === 'feature_count') return 'this.rows.length';

      return `a.${camel(name)}`;
    })
    .join(', ');

/** A field's value as the engine call it names takes it (its `convert`) */
const converted = (field: Field): string => {
  const value = `this.style.${camel(field.name)}`;
  const convert = text(field.api.convert);

  if (!convert) return value;
  if (convert.startsWith('is:')) return `${value} === '${convert.slice(3)}'`;

  return `...convertValue.${convert}(${value})`;
};

/** The layers' styles and options; with `shared`, the style they share first (`FeatureLayerStyle`), its defaults */
const interfaces = (api: Api, layers: FeatureLayer[], shared = true): string[] => {
  const bases = shared ? [...new Set(layers.map((f) => f.base).filter((b) => b !== undefined))] : [];
  const out: string[] = [];

  bases.forEach((base) => {
    out.push(tsDoc(base.doc), `export interface ${base.name}<P = Properties> {`);
    base.fields?.forEach((field) => {
      out.push(tsDoc(field.doc, '  '), `  ${camel(field.name)}: ${fieldType(api, field)};`);
    });
    out.push('}', '');

    const defaults = text(base.api.defaults);

    if (defaults) {
      out.push(tsDoc(`@internal ${base.doc}`), `export const ${defaults} = {`);
      base.fields?.forEach((field) => {
        out.push(`  ${camel(field.name)}: ${field.api.default},`);
      });
      out.push(`} satisfies ${base.name};`, '');
    }
  });
  layers.forEach((layer) => {
    const extendsBase = layer.base ? ` extends ${layer.base.name}<P>` : '';

    out.push(tsDoc(layer.style.doc), `export interface ${layer.style.name}<P = Properties>${extendsBase} {`);
    layer.own.forEach((field) => {
      out.push(tsDoc(field.doc, '  '), `  ${camel(field.name)}: ${fieldType(api, field)};`);
    });
    out.push('}', '');
    out.push(
      tsDoc(layer.options.doc),
      `export interface ${layer.options.name}<P = Properties> extends Partial<${layer.style.name}<P>>, Placement {`,
    );
    layer.options.fields?.forEach((field) => {
      const optional = field.api.option || field.api.optional ? '?' : '';

      out.push(tsDoc(field.doc, '  '), `  ${camel(field.name)}${optional}: ${fieldType(api, field)};`);
    });
    out.push('}', '');
  });

  return out;
};

const styleFunctions = (layers: FeatureLayer[]): string[] =>
  layers.flatMap((layer) => {
    const defaultsName = layer.base && text(layer.base.api.defaults);
    const spread = defaultsName ? `...${defaultsName}, ` : '';
    const defaults = layer.own.map((f) => `${camel(f.name)}: ${f.api.default}`).join(', ');

    return [
      `/** @internal ${layer.options.name} as the layer's style: its defaults, then the options given */`,
      `export const ${lowerFirst(layer.style.name)} = <P>(options: ${layer.options.name}<P>): ${layer.style.name}<P> => {`,
      '  const { data: _, before: __, ...rest } = options;',
      '',
      `  return { ${spread}${defaults}, ...rest };`,
      '};',
      '',
    ];
  });

/** A base call's parameters: one the caller may leave out (`Option<…>`) with `?`, the others as declared (a setter's
 * `Filter<P> | undefined` given, even undefined) */
const callParams = (params: FeatureLayer['calls'][number]['params']): string =>
  params
    .map((p) => (p.optional ? `${p.name}?: ${p.type.replace(/ \| undefined$/, '')}` : `${p.name}: ${p.type}`))
    .join(', ');

/** Methods each one call of the layer's base's method (`send`), its values passed on */
const baseCalls = (calls: FeatureLayer['calls']): string[] =>
  calls.flatMap((call) => {
    const values = call.params.map((p) => p.name).join(', ');
    const body = call.returns === 'void' ? `this.${call.send}(${values});` : `return this.${call.send}(${values});`;

    return [
      tsDoc(call.doc, '  '),
      `  ${call.name}(${callParams(call.params)}): ${call.returns} {`,
      `    ${body}`,
      '  }',
      '',
    ];
  });

/** A layer's class over its own hand-written base (`base`): its style made from its options, its creation's options,
 * its methods calling the base; the base reads its data and sends it */
const ownBaseClass = (layer: FeatureLayer): string[] => {
  const deps = layer.deps.map((d) => camel(d.name));
  const params = [...layer.deps.map((d) => `${camel(d.name)}: ${d.type}`), `options: ${layer.options.name}<P>`];
  const creation = layer.creation.map((f) => camel(f.name));
  const values = [
    ...deps,
    'options.data',
    `${lowerFirst(layer.style.name)}(options)`,
    ...(creation.length ? [`{ ${creation.map((c) => `${c}: options.${c}`).join(', ')} }`] : []),
  ];

  return [
    tsDoc(layer.doc),
    `export class ${layer.layer}<P = Properties> extends ${layer.classBase}<P> {`,
    `  /** @internal Made and placed by \`map.${layer.method}\` */`,
    `  constructor(${params.join(', ')}) {`,
    `    super(${values.join(', ')});`,
    '  }',
    '',
    ...layer.settings.flatMap((setting) => settingMembers(setting, 'this')),
    ...layer.parts.flatMap((part) => [
      tsDoc(part.doc, '  '),
      `  ${part.name}(${part.param}: ${part.type}): void {`,
      `    this.${part.setter}({ ${part.param} });`,
      '  }',
      '',
    ]),
    ...baseCalls(layer.calls),
    '}',
    '',
  ];
};

/** A layer's class: its geometry read and sent to the engine, its features' style, the engine calls of its fields */
const layerClass = (api: Api, layer: FeatureLayer): string[] => {
  const calls = layer.own.filter((f) => text(f.api.engine));
  const creation = layer.creation.map((f) => camel(f.name));
  const creationType = `{ ${layer.creation.map((f) => `${camel(f.name)}?: ${fieldType(api, f)}`).join('; ')} }`;
  const deps = layer.deps.map((d) => camel(d.name));
  const extra = calls.length
    ? [
        '  /** @internal */',
        '  protected applyExtra(engine: Engine, id: number): void {',
        ...calls.map((f) => `    engine.${text(f.api.engine)}(id, ${converted(f)});`),
        '  }',
      ]
    : ['  protected applyExtra(): void {}'];
  const kept = creation.length
    ? [
        `  /** The options of its creation: a change makes the layer anew */`,
        `  private readonly creation: ${creationType};`,
        '',
      ]
    : [];
  const params = [...layer.deps.map((d) => `${camel(d.name)}: ${d.type}`), `options: ${layer.options.name}<P>`];
  const construct = [
    ...kept,
    `  /** @internal Made and placed by \`map.${layer.method}\` */`,
    `  constructor(${params.join(', ')}) {`,
    `    super(${[...deps, 'options.data', `${lowerFirst(layer.style.name)}(options)`].join(', ')});`,
    ...(creation.length ? [`    this.creation = { ${creation.map((c) => `${c}: options.${c}`).join(', ')} };`] : []),
    '  }',
    '',
  ];
  const arrays = `engineArrays.${layer.rows}(this.rows${creation.length ? ', this.creation' : ''})`;

  return [
    tsDoc(layer.doc),
    `export class ${layer.layer}<P = Properties> extends FeatureLayer<P, ${layer.style.name}<P>> {`,
    ...construct,
    '  /** @internal */',
    '  protected read(data: FeatureLayerData<P>): FeatureLayerRows<P> {',
    `    return rowsOf(data, '${layer.rows}');`,
    '  }',
    '',
    '  /** @internal */',
    '  protected add(engine: Engine): number {',
    `    const a = ${arrays};`,
    '',
    `    return engine.${layer.add.name}(${engineArgs(layer.add.params)});`,
    '  }',
    '',
    '  /** @internal */',
    '  protected upload(engine: Engine, id: number): void {',
    `    const a = ${arrays};`,
    '',
    `    engine.${layer.set.name}(${engineArgs(layer.set.params)});`,
    '  }',
    '',
    '  /** @internal */',
    `  protected readonly kind = '${lowerFirst(layer.method.replace(/^add/, ''))}';`,
    '',
    ...extra,
    '}',
    '',
  ];
};

/**
 * What every feature layer does once added (`feature_layers`): the abstract class the declared layers extend, over its
 * hand-written base; its settings kept in the base's fields, sent by the base's
 * methods (`send`); its methods setting one field of a setting (`part`), and those calling the base's method (`send`)
 */
const featureLayerClass = (methods: FeatureLayerMethods): string[] => {
  const params =
    'P, S extends FeatureLayerStyle<P>, D = FeatureLayerData<P>, R extends FeatureRows<P> = FeatureLayerRows<P>';

  return [
    tsDoc(methods.doc),
    `export abstract class ${methods.name}<${params}> extends ${methods.base}<P, S, D, R> {`,
    ...methods.settings.flatMap((setting) => settingMembers(setting, 'this')),
    ...methods.parts.flatMap((part) => [
      tsDoc(part.doc, '  '),
      `  ${part.name}(${part.param}: ${part.type}): void {`,
      `    this.${part.setter}({ ${part.param} } as Partial<S>);`,
      '  }',
      '',
    ]),
    ...baseCalls(methods.calls),
    '}',
    '',
  ];
};

/** A layer's creation options that a method of its own sets (`drape`: `setDrape`) */
const setByMethod = (layer: FeatureLayer): string[] =>
  layer.creation
    .map((f) => camel(f.name))
    .filter((name) => layer.calls.some((c) => c.name === `set${upperFirst(name)}`));

/** A layer's creation options a change makes it anew for: those no method sets */
const rebuilt = (layer: FeatureLayer): string[] =>
  layer.creation.map((f) => camel(f.name)).filter((name) => !setByMethod(layer).includes(name));

/** The keys a layer takes by a method of its own: its data, its filter, the values of a `FeatureLayer` (a layer with
 * settings of its own has none), the creation options a method sets */
const ownSetters = (layer: FeatureLayer): string[] => [
  'data',
  'filter',
  ...(layer.settings.length ? [] : ['values']),
  ...setByMethod(layer),
];

const tables = (layers: FeatureLayer[]): string[] => [
  "/** The declared feature layers' types */",
  `export type FeatureLayerType = ${layers.map((f) => `'${f.kind}'`).join(' | ')};`,
  '',
  "/** The declared feature layers' descriptions (`map.add`'s `{ type, …options }`) */",
  'export type FeatureLayerSpec<P = Properties> =',
  ...layers.map((f) => `  | ({ type: '${f.kind}' } & ${f.options.name}<P>)`),
  '  ;',
  '',
  '/** The handle of a declared feature layer, by its type */',
  'export interface FeatureLayerHandles<P = Properties> {',
  ...layers.map((f) => `  ${f.kind}: ${f.layer}<P>;`),
  '}',
  '',
  `const FEATURE_LAYER_TYPES: ReadonlySet<string> = new Set<FeatureLayerType>([${layers.map((f) => `'${f.kind}'`).join(', ')}]);`,
  '',
  "/** @internal Whether a description is a declared feature layer's */",
  'export const isFeatureLayerSpec = <P>(spec: { type: string }): spec is FeatureLayerSpec<P> =>',
  '  FEATURE_LAYER_TYPES.has(spec.type);',
  '',
  '/** The map these layers are added to: its methods of the declared layers */',
  'interface FeatureLayerMap {',
  ...layers.map((f) => `  ${f.method}<P>(options: ${f.options.name}<P>): ${f.layer}<P>;`),
  '}',
  '',
  '/** @internal Adds a declared feature layer by its description */',
  'export const addFeatureLayer = <P>(',
  '  map: FeatureLayerMap,',
  '  spec: FeatureLayerSpec<P>,',
  '): FeatureLayerHandles<P>[FeatureLayerType] => {',
  '  switch (spec.type) {',
  ...layers.flatMap((f) => [`    case '${f.kind}':`, `      return map.${f.method}<P>(spec);`]),
  '  }',
  '};',
  '',
];

/** The `import type` lines of the types the layers' dependencies name (`GeoMap`), from their module in
 * `wasm-facade.toml`'s `[imports]` */
const dependencyImports = (
  imports: Record<string, string>,
  from: string,
  layers: { deps: { type: string }[] }[],
): string[] =>
  [...new Set(layers.flatMap((l) => l.deps.map((d) => d.type)))].sort().map((type) => {
    const module = imports[type];

    if (!module) throw new Error(`api: the dependency type ${type} is not in wasm-facade.toml's [imports]`);

    return `import type { ${type} } from '${relativeImport(from, module)}';`;
  });

const featuresFile = (
  api: Api,
  layers: FeatureLayer[],
  methods: FeatureLayerMethods | undefined,
  imports: Record<string, string>,
): string => {
  if (!methods) throw new Error('api: the feature layers need what they all do (`feature_layers`)');

  const here = layers.filter((l) => !l.file);

  return joined([
    `// ${HEADER}`,
    '/** The feature layers declared in Rust: their styles and options, their defaults, what they all do, their layers */',
    '',
    ...dependencyImports(imports, FEATURES, here),
    "import type { FeatureLayerData } from '../types.ts';",
    "import type { FeatureTime, Placement } from '../../types.ts';",
    "import type { Ramp } from '../../util/color.ts';",
    "import type { Feature, FeatureCollection, Properties } from '../../util/geojson.ts';",
    "import type { Engine } from '../wasm/isard_webgpu.js';",
    "import type { FeatureRows } from '../../data/columns.ts';",
    'import {',
    '  convertValue,',
    '  engineArrays,',
    `  ${methods.base},`,
    '  type FeatureLayerRows,',
    '  type Filter,',
    '  rowsOf,',
    '  type Size,',
    '  type Styled,',
    "} from '../../data/features.ts';",
    '',
    ...interfaces(api, here),
    ...styleFunctions(here),
    ...featureLayerClass(methods),
    ...here.flatMap((layer) => layerClass(api, layer)),
  ]);
};

/** The tables of every declared feature layer, whatever its trade: their types, descriptions, handles, the keys of a
 * change, `map.add`'s dispatch */
const featureTablesFile = (layers: FeatureLayer[]): string => {
  const modules = [...new Set(layers.map((l) => l.file ?? 'data/features.ts'))].sort();
  const typeImports = modules.map((module) => {
    const names = layers
      .filter((l) => (l.file ?? 'data/features.ts') === module)
      .flatMap((l) => [l.layer, l.options.name])
      .sort();

    return `import type { ${names.join(', ')} } from '${relativeImport(FEATURE_TABLES, `${GENERATED}/${module}`)}';`;
  });

  return joined([
    `// ${HEADER}`,
    "/** The declared feature layers of every trade, as the map adds them: `map.add`'s descriptions and dispatch, the",
    " * bindings' keys */",
    '',
    ...typeImports,
    "import type { Properties } from '../../util/geojson.ts';",
    '',
    ...tables(layers),
  ]);
};

const DESCRIPTIONS = `${GENERATED}/map/layer-descriptions.ts`;

/** A set of keys written out */
const keySet = (keys: string[]): string =>
  keys.length ? `new Set([${keys.map((k) => `'${k}'`).join(', ')}])` : 'new Set()';

/** How a key's own setter is called: with its value (given for undefined, if it has one), with what the description
 * gives it (`given`), or for each entry (`each`) */
const ownSetter = (own: OwnKey): string => {
  if (own.each) return `{ each: '${own.setter}' }`;
  if (own.given) return `{ setter: '${own.setter}', given: (spec) => [${own.given.join(', ')}] }`;

  return `['${own.setter}'${own.default ? `, ${own.default}` : ''}]`;
};

/** A type's keys set by a setter of their own */
const ownTable = (own: OwnKey[]): string => `{ ${own.map((o) => `${o.key}: ${ownSetter(o)}`).join(', ')} }`;

/**
 * The layers a map's description names (`{ type, …options }`), by type: the declared feature layers, the declared map
 * layers (`description`), the hand-written layers (`map/layer-descriptions.ts`); `map.add`'s dispatch, and
 * the keys the bindings and `map.setSpec` compare: those `setStyle` takes, those taken at creation only, those a setter
 * of the layer's own takes
 */
const descriptionsFile = (features: FeatureLayer[], mapLayers: MapLayer[]): string => {
  const described = mapLayers.flatMap((layer) => [
    ...(layer.description
      ? [
          {
            type: layer.description.type,
            layer,
            options: layer.options.name,
            method: layer.method,
            description: layer.description,
          },
        ]
      : []),
    ...layer.adds.flatMap((add) =>
      add.description
        ? [{ type: add.description, layer, options: add.options.name, method: add.method, description: undefined }]
        : [],
    ),
  ]);
  const fromHere = importsFrom(DESCRIPTIONS);
  const modules = [...new Set(described.map((d) => d.layer.file))].sort();

  return joined([
    `// ${HEADER}`,
    "/** The layers a map's description names, by type: `map.add`'s dispatch, the keys the bindings and `map.setSpec`",
    ' * compare */',
    '',
    ...modules.map((module) => {
      const names = [...new Set(described.filter((d) => d.layer.file === module).map((d) => d.options))].sort();

      return `import type { ${names.join(', ')} } from '${fromHere(`generated/${module}`)}';`;
    }),
    "import type { Layer } from '../../layers/layers.ts';",
    "import type { GeoMap } from '../../map.ts';",
    "import { addFeatureLayer, type FeatureLayerSpec, isFeatureLayerSpec } from './feature-layers.ts';",
    'import {',
    '  addHandWritten,',
    '  HAND_WRITTEN_STYLE_KEYS,',
    '  type HandWrittenLayerSpec,',
    "} from '../../map/layer-descriptions.ts';",
    '',
    '/** A layer by its type and the options of its `add…` method (`GeoMap.add`) */',
    'export type LayerSpec<P = Record<string, unknown>> =',
    '  | FeatureLayerSpec<P>',
    ...described.map((d) => `  | ({ type: '${d.type}' } & ${d.options})`),
    '  | HandWrittenLayerSpec<P>;',
    '',
    "/** @internal The keys `setStyle` takes, by type; `'all'`: every key but the data (the feature layers) */",
    "export const LAYER_STYLE_KEYS: Record<LayerSpec['type'], 'all' | ReadonlySet<string>> = {",
    ...features.map((f) => `  ${f.kind}: 'all',`),
    ...described.map((d) => `  ${d.type}: ${keySet(d.description?.styleKeys ?? [])},`),
    '  ...HAND_WRITTEN_STYLE_KEYS,',
    '};',
    '',
    '/** @internal The keys a layer takes at its creation only, by type: a change makes it anew (whatever its style keys',
    ' * say) */',
    "export const LAYER_CREATION_KEYS: Partial<Record<LayerSpec['type'], ReadonlySet<string>>> = {",
    ...features.filter((f) => rebuilt(f).length > 0).map((f) => `  ${f.kind}: ${keySet(rebuilt(f))},`),
    '};',
    '',
    '/** @internal How the setter a layer has for a key of its description is called: with its value (`fallback` for',
    ' * undefined), with several values of the description (`given`), or for each entry of a dictionary (`each`) */',
    'export type OwnSetter =',
    '  | readonly [setter: string, fallback?: unknown]',
    '  | { readonly setter: string; readonly given: (spec: Record<string, unknown>) => unknown[] }',
    '  | { readonly each: string };',
    '',
    '/** @internal The keys a layer takes by a setter of its own, by type */',
    "export const LAYER_OWN_SETTERS: Partial<Record<LayerSpec['type'], Readonly<Record<string, OwnSetter>>>> = {",
    ...features.map(
      (f) => `  ${f.kind}: ${ownTable(ownSetters(f).map((key) => ({ key, setter: `set${upperFirst(key)}` })))},`,
    ),
    ...described
      .filter((d) => d.description?.own.length)
      .map((d) => `  ${d.type}: ${ownTable(d.description?.own ?? [])},`),
    '};',
    '',
    '/** @internal Adds the layer a description gives with the `add…` method of its type; an unknown type throws */',
    'export const addSpec = <P = Record<string, unknown>>(map: GeoMap, spec: LayerSpec<P>): Layer => {',
    '  if (isFeatureLayerSpec<P>(spec)) return addFeatureLayer<P>(map, spec);',
    '  switch (spec.type) {',
    ...described.flatMap((d) => [`    case '${d.type}':`, `      return map.${d.method}(spec);`]),
    '    default:',
    '      return addHandWritten<P>(map, spec);',
    '  }',
    '};',
  ]);
};

/** The import of the names a layer's file takes from an SDK module (`types`): a constant (`DEFAULT_FONT`, in capitals,
 * a default of its style) as a value, the others as types */
const typeImport = (names: string[], module: string): string => {
  const isConstant = (name: string) => /^[A-Z][A-Z0-9_]+$/.test(name);

  if (!names.some(isConstant)) return `import type { ${names.join(', ')} } from '${module}';`;

  return `import { ${names.map((n) => (isConstant(n) ? n : `type ${n}`)).join(', ')} } from '${module}';`;
};

/** A feature layer's own file (`file`): its style and options, their defaults, its class over its hand-written base */
const ownFeatureLayerFile = (api: Api, model: Model, layer: FeatureLayer, imports: Record<string, string>): string => {
  const path = `${GENERATED}/${layer.file}`;
  const fromHere = importsFrom(path);
  const body = joined([...interfaces(api, [layer], false), ...styleFunctions([layer]), ...ownBaseClass(layer)]);
  // The shared modules' names the body uses, each imported only if used (`type` for a type)
  const used = (names: string[], module: string): string[] => {
    const found = names.filter((n) => new RegExp(`\\b${n.replace(/^type /, '')}\\b`).test(body));

    if (!found.length) return [];

    // Only types: one `import type` (biome's style)
    return found.every((n) => n.startsWith('type '))
      ? [`import type { ${found.map((n) => n.slice(5)).join(', ')} } from '${fromHere(module)}';`]
      : [`import { ${found.join(', ')} } from '${fromHere(module)}';`];
  };

  return joined([
    `// ${HEADER}`,
    `/** ${layer.layer}, declared in Rust: its style and options, their defaults, its class over its base */`,
    '',
    ...dependencyImports(imports, path, [layer]),
    ...otherFileImports(path, declaredTypes(api, model), body),
    ...used(['FEATURE_DEFAULTS', 'type FeatureLayerStyle'], 'generated/data/features.ts'),
    ...used(['type FeatureData', 'type Filter', 'type Position', 'type Size', 'type Styled'], 'data/features.ts'),
    ...used(['type Feature', 'type Properties'], 'util/geojson.ts'),
    ...layer.types.map(({ module, names }) => typeImport(names, fromHere(module))),
    `import { ${layer.classBase} } from '${fromHere(layer.converters ?? '')}';`,
    '',
    body,
  ]);
};

// ── Layer groups

/** A group's options (`group_options`): a field optional where it is an `Option` or has a `default` */
const groupOptions = (api: Api, group: LayerGroup): string[] => {
  const generics = group.generics ? `<${group.generics}>` : '';

  return [
    tsDoc(group.options.doc),
    `export interface ${group.options.name}${generics}${group.placement ? ' extends Placement' : ''} {`,
    ...(group.options.fields ?? []).flatMap((f) => {
      const option = /^Option<(.*)>$/.exec(f.type);
      const type = text(f.api.ts) ?? tsType(api, option?.[1] ?? f.type);
      const optional = option !== null || f.api.default !== undefined;

      return [tsDoc(f.doc, '  '), `  ${camel(f.name)}${optional ? '?' : ''}: ${type};`];
    }),
    '}',
  ];
};

/** A type's parameters as it is used (`P = Properties`: `<P>`), and the ones a layer's class names (`FillLayer<T>`) */
const typeArguments = (generics: string | undefined): string =>
  generics
    ? `<${generics
        .split(',')
        .map((g) => (g.split('=')[0] ?? '').trim())
        .join(', ')}>`
    : '';
const argumentsOf = (type: string): string => /<.*>$/.exec(type)?.[0] ?? '';

/**
 * A group of feature layers' file (`layer_group`): its options, what its function returns (its layers, `setData`,
 * `remove`), and the function adding its layers to the map, each with its ready-made options
 */
const layerGroupFile = (api: Api, group: LayerGroup): string => {
  const path = `${GENERATED}/${group.file}`;
  const generics = group.generics ? `<${group.generics}>` : '';
  const used = typeArguments(group.generics);
  const names = group.layers.map((l) => l.name);
  const defaults = (group.options.fields ?? []).filter((f) => f.api.default !== undefined);
  // What the layers' options name bare: the data where it is an option, the options with a default
  const read = [
    ...(group.data.positional ? [] : ['data']),
    ...defaults.map((f) => `${camel(f.name)} = ${f.api.default}`),
  ];
  const host = [...new Set([...group.layers.map((l) => l.method), ...group.host])].map((m) => `'${m}'`);
  const before = group.placement ? ['...(options.before ? { before: options.before } : {}),'] : [];
  const params = [
    `map: Pick<GeoMap, ${host.join(' | ')}>`,
    ...(group.data.positional ? [`${group.data.name}: ${group.data.type}`] : []),
    `options: ${group.options.name}${used}${group.data.positional ? ' = {}' : ''}`,
  ];
  const dataOf = (layer: GroupLayer): string => layer.values.find((v) => v.name === 'data')?.value ?? group.data.name;

  return joined([
    `// ${HEADER}`,
    `/** \`${group.function}\`, declared in Rust: its options, its layers added to the map together */`,
    '',
    `import type { GeoMap } from '${importsFrom(path)('map.ts')}';`,
    ...(group.placement ? [`import type { Placement } from '${importsFrom(path)('types.ts')}';`] : []),
    ...group.types.map(({ module, names: types }) => typeImport(types, importsFrom(path)(module))),
    ...(group.prepare ? [`import { ${group.prepare} } from '${importsFrom(path)(group.converters ?? '')}';`] : []),
    '',
    ...groupOptions(api, group),
    '',
    tsDoc(group.doc),
    `export interface ${group.name}${generics} {`,
    ...group.layers.flatMap((l) => [tsDoc(l.doc, '  '), `  readonly ${l.name}: ${l.type};`]),
    `  /** Replaces what its layers show */`,
    `  setData(${group.data.name}: ${group.data.type}): void;`,
    `  /** Takes its layers off the map */`,
    '  remove(): void;',
    '}',
    '',
    tsDoc(`Adds ${lowerFirst(group.doc)}`),
    `export const ${group.function} = ${generics}(${params.join(', ')}): ${group.name}${used} => {`,
    ...(read.length ? [`  const { ${read.join(', ')} } = options;`] : []),
    ...(group.prepare
      ? [`  const preparing = ${group.prepare}(map, options);`, `  let prepared = preparing.of(${group.data.name});`]
      : []),
    ...group.layers.flatMap((l) => [
      `  const ${l.name} = map.${l.method}${argumentsOf(l.type)}({`,
      ...l.values.map(({ name, value }) => (name === value ? `    ${name},` : `    ${name}: ${value},`)),
      ...before.map((line) => `    ${line}`),
      '  });',
    ]),
    '',
    '  return {',
    ...names.map((name) => `    ${name},`),
    `    setData: (${group.data.name}) => {`,
    ...(group.prepare ? [`      prepared = preparing.of(${group.data.name});`] : []),
    ...group.layers.map((l) => `      ${l.name}.setData(${dataOf(l)});`),
    '    },',
    '    remove: () => {',
    ...names.map((name) => `      ${name}.remove();`),
    ...(group.prepare ? ['      preparing.release();'] : []),
    '    },',
    '  };',
    '};',
  ]);
};

/** What GeoMap's methods give a layer's dependency, by its name: the map itself */
const GIVEN: Record<string, string> = { map: 'this.host' };

/** GeoMap's methods adding the feature layers: each layer made with its dependencies and its options, then placed */
const addMethods = (layers: FeatureLayer[]): string[] =>
  layers.flatMap((layer) => {
    const deps = layer.deps.map((d) => {
      const given = GIVEN[camel(d.name)];

      if (!given) throw new Error(`api: ${layer.layer}'s dependency ${d.name}: GeoMap has nothing to give it`);

      return given;
    });

    return [
      tsDoc(layer.doc, '  '),
      `  ${layer.method}<P = Record<string, unknown>>(options: ${layer.options.name}<P>): ${layer.layer}<P> {`,
      `    return this.place(new ${layer.layer}<P>(${[...deps, 'options'].join(', ')}), options.before);`,
      '  }',
      '',
    ];
  });

// ── Layers made by another object (the vector layer)

/** A layer's companions: the abstract class of the methods written by hand (its host), which the layer calls */
const companionsClass = (api: Api, layer: LayerClass): string[] => [
  tsDoc(layer.companions.doc),
  `export abstract class ${layer.companions.name}Api {`,
  ...layer.companions.methods.flatMap((m) => {
    const params = m.params
      .map((p) => `${camel(p.name)}${p.optional ? '?' : ''}: ${p.ts ?? tsType(api, p.rust)}`)
      .join(', ');
    const result = m.async ? `Promise<${m.ts ?? 'void'}>` : (m.ts ?? 'void');

    return [tsDoc(m.doc, '  '), `  abstract ${m.name}(${params}): ${result};`];
  }),
  '}',
  '',
];

/** The companions' method a change calls, if any: the host's (`this.host`), or the layer's own base's (`this`) */
const told = (companion: string | undefined, args: string, on = 'this.host'): string[] =>
  companion ? [`    ${on}.${companion}(${args});`] : [];

/** What a setting keeps: its value, and those its setter takes after it */
const keptOf = (s: LayerSetting): { name: string; type: string }[] => [{ name: s.name, type: s.type }, ...s.more];

/** The doc of what a setting keeps under `name`: the setting's own for its value; for a value its setter takes after
 * it, which value of which setter it is (a Rust parameter has no doc of its own) */
const keptDoc = (s: LayerSetting, name: string): string => {
  const extra = s.more.find((m) => m.name === name);

  return extra ? `The \`${name}\` \`${s.setter}\` was last given (${extra.default} when left out)` : s.doc;
};

/** What a setting keeps, as given to what sends it */
const settingValues = (s: LayerSetting): string =>
  keptOf(s)
    .map(({ name }) => `this.${name}`)
    .join(', ');

/** A setting's value sent to engine `engine`'s layer `id`: by its engine call (its values made by `args`), its function
 * (`convert`) or its layer's base's method (`send`) */
const sent = (s: LayerSetting, engine: string, id: string, value: string): string => {
  if (s.send) return `this.${s.send}(${engine}, ${id}, ${value})`;
  if (s.args) return `${engine}.${s.engine}(${id}, ...${s.args}(${value}))`;

  return s.convert ? `${s.convert}(${engine}, ${id}, ${value})` : `${engine}.${s.engine}(${id}, ${value})`;
};

/** The option a setting starts at, `options` holding it: its default when left out, which may start at the option itself
 * (`options.playing ?? true`) */
const startOf = (s: LayerSetting): string => {
  const option = `options.${s.name}`;

  if (!s.default) return option;

  return s.default.startsWith(`${option} ??`) ? s.default : `${option} ?? ${s.default}`;
};

/** How long a wait lasts before it is rejected, by default (ms), as its method's `timeout` option says */
const WAIT_TIMEOUT = '30_000';

/** The expression of the answer a wait reads: the engine's, given the layer's id and the method's parameters, read by its converter,
 * undefined while the layer has no id */
const waited = (w: LayerWait): string =>
  `(this.id < 0 ? undefined : ${w.ready}(this.map.engine.${w.engine}(${['this.id', ...w.params.map((p) => p.name)].join(', ')})))`;

/** A method waiting for a state of the engine (`wait`): resolved with the value read, rejected past `timeout` */
const waitMembers = (w: LayerWait): string[] => [
  tsDoc(w.doc, '  '),
  `  ${w.name}(${[...w.params.map((p) => `${p.name}: ${p.type}`), `{ timeout = ${WAIT_TIMEOUT} } = {}`].join(', ')}): Promise<${w.returns}> {`,
  `    return this.until(() => ${waited(w)}, timeout, '${w.called}');`,
  '  }',
  '',
];

/** A setting's value sent to a new layer `id` of `engine`; one that may be undefined only once it has a value (the
 * engine's layer starts without it) */
const sentOnCreation = (s: LayerSetting, engine: string, id: string): string => {
  const line = `${sent(s, engine, id, settingValues(s))};`;

  return s.type.endsWith('| undefined') ? `if (this.${s.name} !== undefined) ${line}` : line;
};

/** A waiting setting's setter (`wait`): the value kept and sent, then the state of the engine waited for. Set again
 * before that state, a wait without a result is resolved at once: what follows it runs before what follows the new
 * one, which has the last word (two `refine` in a row: the second box's) */
const waitingSetter = (s: LayerSetting, wait: LayerWait): string[] => [
  tsDoc(s.doc, '  '),
  `  async ${s.setter}(${s.param}: ${s.type}, { timeout = ${WAIT_TIMEOUT} } = {}): Promise<${wait.returns}> {`,
  `    this.${s.name} = ${s.param};`,
  `    if (this.id >= 0) ${sent(s, 'this.map.engine', 'this.id', `this.${s.name}`)};`,
  '    this.map.requestRender();',
  ...(wait.returns === 'void'
    ? [
        `    const set = this.${s.name};`,
        '',
        `    await this.until(() => (this.${s.name} !== set || ${waited(wait)}), timeout, '${wait.called}');`,
      ]
    : [`    return this.until(() => ${waited(wait)}, timeout, '${wait.called}');`]),
  '  }',
  '',
];

/** A setting's setter and getter; a merged setting (`merge`) takes some of its fields, the others kept */
const settingMembers = (s: LayerSetting, on = 'this.host'): string[] =>
  s.wait ? waitingSetter(s, s.wait) : plainSettingMembers(s, on);

/** What leaves a setter given what is kept already: nothing sent, no frame. A value that is not a number nor a boolean
 * may hold something else than when it was given: sent again */
const sameValue = (s: LayerSetting): string[] => {
  if (s.merge) return [`    if (this.unchanged(this.${s.name}, ${s.param})) return;`];
  if (s.more.length > 0 || !['boolean', 'number'].includes(s.type)) return [];

  return [`    if (${s.param} === this.${s.name}) return;`];
};

const plainSettingMembers = (s: LayerSetting, on: string): string[] => [
  tsDoc(s.doc, '  '),
  `  ${s.setter}(${[`${s.param}: ${s.merge ? `Partial<${s.type}>` : s.type}`, ...s.more.map((m) => `${m.name} = ${m.default}`)].join(', ')}): void {`,
  ...told(s.check, s.merge ? `{ ...this.${s.name}, ...${s.param} }` : s.param, on),
  ...sameValue(s),
  ...(s.merge
    ? [
        `    const before = this.${s.name};`,
        '',
        `    this.${s.name} = { ...before, ...${s.param} };`,
        '    try {',
        `      if (this.id >= 0) ${sent(s, 'this.map.engine', 'this.id', settingValues(s))};`,
        '    } catch (error) {',
        '      // Refused: the one drawn stays',
        `      this.${s.name} = before;`,
        '      throw error;',
        '    }',
      ]
    : [
        `    this.${s.name} = ${s.param};`,
        ...s.more.map((m) => `    this.${m.name} = ${m.name};`),
        `    if (this.id >= 0) ${sent(s, 'this.map.engine', 'this.id', settingValues(s))};`,
      ]),
  ...told(s.companion, `this.${s.name}`, on),
  '    this.map.requestRender();',
  '  }',
  '',
  ...keptOf(s).flatMap(({ name, type }) => [
    tsDoc(keptDoc(s, name), '  '),
    `  get${upperFirst(name)}(): ${type} {`,
    `    return this.${name};`,
    '  }',
    '',
  ]),
];

/** The setter and getter of a dictionary's entries (`entries`): each kept by its name, then sent */
const entriesMembers = (e: LayerEntries, layer: string): string[] => [
  tsDoc(e.doc, '  '),
  `  ${e.setter}(name: string, ${e.param.name}: ${e.param.type}): void {`,
  ...(e.declared
    ? [
        `    if (!this.${e.name}.has(name)) throw new Error(\`isard: no ${e.name.replace(/s$/, '')} \${name} declared for this ${layer}\`);`,
      ]
    : []),
  `    this.${e.name}.set(name, ${e.param.name});`,
  `    if (this.id >= 0) ${e.convert}(this.map.engine, this.id, name, ${e.param.name});`,
  '    this.map.requestRender();',
  '  }',
  '',
  `  /** What \`${e.setter}\` was last given for \`name\`, or its creation; undefined: none of this name */`,
  `  ${e.getter}(name: string): ${e.value} | undefined {`,
  `    return this.${e.name}.get(name);`,
  '  }',
  '',
];

/** A change of the engine's layer nothing keeps (`call`) */
const callMembers = (c: LayerCall): string[] => [
  tsDoc(c.doc, '  '),
  `  ${c.name}(${c.params.map((p) => `${p.name}: ${p.type}`).join(', ')}): void {`,
  `    if (this.id >= 0) ${c.call}(${['this.map.engine', 'this.id', ...c.params.map((p) => p.name)].join(', ')});`,
  '    this.map.requestRender();',
  '  }',
  '',
];

/** The setter and getter of the one value each style layer has in a group (`setFilter`) */
const keyedValueMembers = (k: LayerKeyed): string[] => [
  tsDoc(k.doc, '  '),
  `  ${k.setter}(layer: string, ${k.group}: Json): void {`,
  '    this.checkStyleLayer(layer);',
  // Sent first: one the engine refuses is not kept. JavaScript may give undefined, as MapLibre takes it: none
  `    if (this.styleSent()) this.map.engine.${k.engine}(this.id, layer, JSON.stringify(${k.group} ?? null));`,
  `    this.${k.group}.set(layer, ${k.group} ?? null);`,
  '    this.propertiesChanged();',
  ...told(k.companion, ''),
  '    this.map.requestRender();',
  '  }',
  '',
  `  /** The ${k.group} of style layer \`layer\`: as set (\`${k.setter}\`), else as the style has it; undefined: none */`,
  `  ${k.getter}(layer: string): Json | undefined {`,
  `    return this.valueOf(this.${k.group}, '${k.group}', layer);`,
  '  }',
  '',
];

/** The setter and getter of the properties each style layer has by name in a group (`setPaintProperty`) */
const keyedPropertyMembers = (k: LayerKeyed): string[] => [
  tsDoc(k.doc, '  '),
  `  ${k.setter}(layer: string, name: string, value: Json): void {`,
  '    this.checkStyleLayer(layer);',
  `    if (this.unchanged(this.${k.group}.get(layer) ?? {}, { [name]: value })) return;`,
  `    this.${k.group}.set(layer, { ...this.${k.group}.get(layer), [name]: value });`,
  '    this.propertiesChanged();',
  `    if (this.styleSent()) this.map.engine.${k.engine}(this.id, layer, name, JSON.stringify(value));`,
  ...told(k.companion, ''),
  '    this.map.requestRender();',
  '  }',
  '',
  `  /** Property \`name\` of the ${k.group} of style layer \`layer\`: as set (\`${k.setter}\`), else as the style has it;`,
  '   * undefined: its default */',
  `  ${k.getter}(layer: string, name: string): Json | undefined {`,
  `    return this.propertyOf(this.${k.group}.get(layer), '${k.group}', layer, name);`,
  '  }',
  '',
];

/** What was set in a group, kept by style layer */
const keyedField = (k: LayerKeyed): string[] =>
  k.named
    ? [
        `  /** The ${k.group} properties set, by style layer (\`${k.setter}\`), sent again to an engine made anew */`,
        `  private readonly ${k.group} = new Map<string, Record<string, Json>>();`,
      ]
    : [
        `  /** The ${k.group} set, by style layer (\`${k.setter}\`), sent again to an engine made anew */`,
        `  private readonly ${k.group} = new Map<string, Json>();`,
      ];

/** What was set in a group, sent to the engine */
const keyedSent = (k: LayerKeyed): string[] =>
  k.named
    ? [
        `    this.${k.group}.forEach((set, layer) => {`,
        '      if (!this.drawsStyleLayer(layer)) return;',
        '      Object.entries(set).forEach(([name, value]) => {',
        `        engine.${k.engine}(id, layer, name, JSON.stringify(value));`,
        '      });',
        '    });',
      ]
    : [
        `    this.${k.group}.forEach((value, layer) => {`,
        '      if (!this.drawsStyleLayer(layer)) return;',
        '      try {',
        `        engine.${k.engine}(id, layer, JSON.stringify(value));`,
        '      } catch (error) {',
        '        // Set before the style was there to check it: not kept, the others still sent',
        '        console.warn(String(error));',
        `        this.${k.group}.delete(layer);`,
        '        this.propertiesChanged();',
        '      }',
        '    });',
      ];

const layerClassOf = (layer: LayerClass): string[] => {
  const params = [...layer.deps.map((d) => `${camel(d.name)}: ${d.type}`), `options: ${layer.options.name}`];
  const setTypes = layer.keyed.map((k) => `${k.group}: ${k.named ? 'Record<string, Json>' : 'Json | undefined'}`);
  const setValues = layer.keyed.map((k) => `${k.group}: this.${k.group}.get(layer)${k.named ? ' ?? {}' : ''}`);

  return [
    tsDoc(layer.doc),
    `export class ${layer.name} extends ${layer.name}Base {`,
    ...layer.settings.flatMap((s) => [tsDoc(s.doc, '  '), `  private ${s.name}: ${s.type};`]),
    ...layer.keyed.flatMap(keyedField),
    '',
    `  /** @internal Made and placed by its maker (\`VectorTiles.vectors\`) */`,
    `  constructor(${params.join(', ')}) {`,
    `    super(${[...layer.deps.map((d) => camel(d.name)), 'options'].join(', ')});`,
    ...layer.settings.map((s) => `    this.${s.name} = ${startOf(s)};`),
    '  }',
    '',
    ...layer.settings.flatMap((setting) => settingMembers(setting)),
    ...layer.keyed.flatMap((k) => (k.named ? keyedPropertyMembers(k) : keyedValueMembers(k))),
    '  /** @internal Its settings to the engine (a layer created, on an engine made anew too) */',
    '  protected applySettings(engine: Engine, id: number): void {',
    ...layer.settings.map((s) => `    ${sentOnCreation(s, 'engine', 'id')}`),
    '  }',
    '',
    '  /** @internal The properties set, to the engine once the style is there; those of a style layer no longer drawn',
    '   * reported */',
    '  protected applyProperties(engine: Engine, id: number): void {',
    ...layer.keyed.flatMap(keyedSent),
    '  }',
    '',
    '  /** @internal The properties set to style layer `layer`, by group */',
    `  protected propertiesSet(layer: string): { ${setTypes.join('; ')} } {`,
    `    return { ${setValues.join(', ')} };`,
    '  }',
    '}',
    '',
  ];
};

const vectorsFile = (api: Api, layers: LayerClass[], imports: Record<string, string>): string =>
  joined([
    `// ${HEADER}`,
    '/** The layers made by another object than the map, declared in Rust: their options, their companions, their class',
    ' * over its hand-written base (`vectors.ts`) */',
    '',
    "import type { Tiles3dLayer, Tiles3dOptions } from '../city/tiles3d.ts';",
    ...dependencyImports(imports, VECTORS, layers),
    "import { sendDrape } from '../../layers/layers.ts';",
    "import type { Json, StyleLayer } from '../../style/style.ts';",
    "import type { RoofMode } from '../types.ts';",
    "import type { Drape, Placement } from '../../types.ts';",
    "import type { Engine } from '../wasm/isard_webgpu.js';",
    `import { ${layers.map((l) => `${l.name}Base`).join(', ')} } from '../../cartography/vectors.ts';`,
    '',
    ...layers.flatMap((layer) => [
      tsDoc(layer.options.doc),
      `export interface ${layer.options.name} extends Placement {`,
      ...(layer.options.fields ?? []).flatMap((f) => [
        tsDoc(f.doc, '  '),
        `  ${camel(f.name)}?: ${fieldType(api, f).replace(/ \| undefined$/, '')};`,
      ]),
      '}',
      '',
      ...companionsClass(api, layer),
      ...layerClassOf(layer),
    ]),
  ]);

// ── Layers the map adds that are not feature layers (the models)

/** The values of a map layer's creation its options give, not its settings (`created`) */
const namedCreation = (layer: MapLayer): { name: string; convert: string | undefined }[] =>
  layer.creation.flatMap((c) => (c.setting ? [] : [c]));

/** A value of a map layer's creation as its engine call takes it, `from` holding those its options give */
const creationValue = (value: LayerCreation, from: string): string => {
  const { setting } = value;

  if (setting) return setting.args ? `...${setting.args}(${settingValues(setting)})` : settingValues(setting);

  return value.convert ? `${value.convert}(${from}.${value.name})` : `${from}.${value.name}`;
};

/** The options of a map layer's creation that only the SDK gives (`internal`: the placement `addSplats` makes): of its
 * constructor, not of its public options */
const internalOptions = (layer: MapLayer): Field[] => (layer.options.fields ?? []).filter((f) => f.api.internal);

/** The type of value `name` of a map layer's creation: its option's */
const creationType = (api: Api, layer: MapLayer, name: string): string => {
  const internal = internalOptions(layer).find((f) => camel(f.name) === name);

  return internal ? fieldType(api, internal) : `${layer.options.name}['${name}']`;
};

/** The field keeping the values of a map layer's creation: none where its base makes them each time (`values`) or where
 * its engine call takes none (an image in the scene, placed by its settings) */
const creationField = (api: Api, layer: MapLayer): string[] => {
  if (layer.values || (!layer.prepare && layer.creation.length === 0)) return [];
  if (layer.prepare)
    return [
      `  /** What its creation takes, made once from its options (\`${layer.prepare}\`)${layer.releases ? ', let go once it is removed' : ''} */`,
      `  private readonly creation: ReturnType<typeof ${layer.prepare}>;`,
    ];

  return [
    '  /** The options of its creation */',
    `  private readonly creation: { ${namedCreation(layer)
      .map(({ name }) => `${name}: ${creationType(api, layer, name)}`)
      .join('; ')} };`,
  ];
};

/** A map layer's options ready-made: its constants, then the function giving them from what it takes, the options
 * given over them */
const presetOf = (preset: MapLayerPreset, options: string): string[] => {
  const constants = preset.values.flatMap(({ value, constant }) =>
    constant ? [tsDoc(constant.doc), `export const ${constant.name} = ${value};`, ''] : [],
  );
  const values = preset.values.map(({ name, value, constant }) => {
    const written = constant?.name ?? value;

    return written === name ? name : `${name}: ${written}`;
  });
  const params = [...preset.params.map((p) => `${p.name}: ${p.type}`), `options: Partial<${options}> = {}`];

  return [
    ...constants,
    tsDoc(preset.doc),
    `export const ${preset.name} = (${params.join(', ')}): ${options} => ({`,
    `  ${[...values, '...options'].join(', ')},`,
    '});',
    '',
  ];
};

/** A query's parameters: those that may be undefined at its end left out too (`featureAt(index, node?)`) */
const queryParams = (params: { name: string; type: string }[]): string => {
  const required = params.reduce((count, p, i) => (p.type.endsWith(' | undefined') ? count : i + 1), 0);

  return params
    .map((p, i) => (i < required ? `${p.name}: ${p.type}` : `${p.name}?: ${p.type.replace(/ \| undefined$/, '')}`))
    .join(', ');
};

/** The fields of a map layer's options that flatten a struct into them (a point cloud's style) */
const flattened = (options: Declared): Field[] => (options.fields ?? []).filter((f) => f.api.flatten);

/** The converters a map layer's file imports from its converters' module, each once. `sendDrape` is not one of them:
 * it is the map's layers' own (`layers/layers.ts`) */
const mapLayerConverters = (layer: MapLayer): string[] =>
  [
    ...new Set([
      layer.prepare,
      ...layer.settings.flatMap((s) => [s.convert, s.args, s.wait?.ready]),
      ...layer.entries.map((e) => e.convert),
      ...layer.calls.map((c) => c.call),
      ...layer.queries.map((q) => q.convert),
      ...layer.waits.map((w) => w.ready),
      ...layer.presets.flatMap((p) => p.converters),
      ...namedCreation(layer).map((c) => c.convert),
    ]),
  ].filter((c): c is string => c !== undefined && c !== 'sendDrape');

/** The interfaces of a map layer's options: its own, and those of its other ways to be added */
const mapLayerOptions = (layer: MapLayer): Declared[] => [layer.options, ...layer.adds.map((a) => a.options)];

/** The types a map layer's file names, as one text to search for those to import */
const mapLayerTypesUsed = (api: Api, layer: MapLayer): string =>
  [
    ...mapLayerOptions(layer)
      .flatMap((o) => o.fields ?? [])
      .map((f) => fieldType(api, f)),
    ...layer.settings.flatMap((s) => keptOf(s).map(({ type }) => type)),
    ...layer.entries.map((e) => `${e.param.type} ${e.value}`),
    ...layer.queries.map((q) => q.returns),
    ...layer.waits.map((w) => w.returns),
    ...layer.presets.flatMap((p) => p.params.map((param) => param.type)),
  ].join(' ');

/** A map layer's file's imports (the file at `path`) */
const mapLayerImports = (
  api: Api,
  model: Model,
  layer: MapLayer,
  imports: Record<string, string>,
  path: string,
): string[] => {
  const fromHere = importsFrom(path);
  const typesUsed = mapLayerTypesUsed(api, layer);
  const fromConverters = [...(layer.base ? [layer.base] : []), ...mapLayerConverters(layer)];
  const drapes = layer.settings.some((s) => s.convert === 'sendDrape');
  const fromLayers = [...(layer.base ? [] : ['Layer']), ...(drapes ? ['sendDrape'] : [])];

  return [
    ...dependencyImports(imports, path, [layer]),
    ...(fromLayers.length ? [`import { ${fromLayers.join(', ')} } from '${fromHere('layers/layers.ts')}';`] : []),
    `import type { ${flattened(layer.options).length ? 'Optional, ' : ''}Placement } from '${fromHere('types.ts')}';`,
    ...(/\bFeature\b/.test(typesUsed) ? [`import type { Feature } from '${fromHere('util/geojson.ts')}';`] : []),
    ...otherFileImports(path, declaredTypes(api, model), typesUsed),
    ...layer.types.map(({ module, names }) => typeImport(names, fromHere(module))),
    `import type { Engine } from '${fromHere('generated/wasm/isard_webgpu.js')}';`,
    // The converters' module, when the layer has a base or a converter
    ...(fromConverters.length ? [`import { ${fromConverters.join(', ')} } from '${fromHere(layer.converters)}';`] : []),
  ];
};

/** An interface of a map layer's options; a flattened struct's fields are options too, each optional (a point cloud's
 * style) */
const mapLayerOptionsInterface = (api: Api, options: Declared): string[] => [
  tsDoc(options.doc),
  `export interface ${options.name} extends ${[...flattened(options).map((f) => `Optional<${f.type}>`), 'Placement'].join(', ')} {`,
  ...(options.fields ?? [])
    .filter((f) => !f.api.flatten && !f.api.internal)
    .flatMap((f) => [tsDoc(f.doc, '  '), `  ${camel(f.name)}${f.api.required ? '' : '?'}: ${fieldType(api, f)};`]),
  '}',
  '',
];

/** A map layer's constructor: the values of its creation kept, its entries, each setting at its option or default */
const mapLayerConstructor = (api: Api, layer: MapLayer): string[] => {
  const first = layer.deps[0];

  if (!first) throw new Error(`api: ${layer.name} takes the map first (\`deps\`)`);

  const creation = namedCreation(layer);
  const own = internalOptions(layer).map((f) => `${camel(f.name)}?: ${fieldType(api, f)}`);
  const optionsType = own.length ? `${layer.options.name} & { ${own.join('; ')} }` : layer.options.name;
  const params = [...layer.deps.map((d) => `${camel(d.name)}: ${d.type}`), `options: ${optionsType}`];
  const optionNames = new Set(optionFields(api, layer.options).map((f) => camel(f.name)));
  // A setting's value before any change: its option, else its default; a default alone where no option has its name
  const initial = (s: LayerSetting): string => {
    if (!optionNames.has(s.name)) return s.default ?? 'undefined';

    return startOf(s);
  };

  return [
    `  /** @internal Made and placed by \`map.${layer.method}\` */`,
    `  constructor(${params.join(', ')}) {`,
    `    super(${layer.base ? `${camel(first.name)}, options` : camel(first.name)});`,
    ...(layer.values || (!layer.prepare && creation.length === 0)
      ? []
      : [
          layer.prepare
            ? `    this.creation = ${layer.prepare}(options);`
            : `    this.creation = { ${creation.map(({ name }) => `${name}: options.${name}`).join(', ')} };`,
        ]),
    ...layer.entries.map((e) => `    this.${e.name} = new Map(Object.entries(options.${e.name} ?? {}));`),
    ...layer.settings.flatMap((s) => [
      `    this.${s.name} = ${initial(s)};`,
      ...s.more.map(
        (m) => `    this.${m.name} = ${optionNames.has(m.name) ? `options.${m.name} ?? ` : ''}${m.default};`,
      ),
    ]),
    ...(layer.releases ? ['    this.whenRemoved.push(this.creation.release);'] : []),
    '  }',
    '',
  ];
};

/** A map layer's query: what the engine answers for the layer, undefined while the engine does not have it */
const queryMembers = (q: LayerQuery): string[] => {
  const answer = `this.map.engine.${q.engine}(${['this.id', ...q.params.map((p) => p.name)].join(', ')})`;

  return [
    tsDoc(q.doc, '  '),
    `  ${q.name}(${queryParams(q.params)}): ${q.returns} {`,
    `    return this.id < 0 ? undefined : ${q.convert ? `${q.convert}(${answer})` : answer};`,
    '  }',
    '',
  ];
};

/** A map layer added to an engine (`attach`), and what it sends again once every layer is there (`relink`) */
const mapLayerCreation = (layer: MapLayer): string[] => {
  // The values of its creation: made by its base each time (`values`), or kept from its options
  const creationOf = layer.values ? 'values' : 'this.creation';
  const sends = [
    ...layer.entries.flatMap((e) => [
      `this.${e.name}.forEach((value, name) => {`,
      `  ${e.convert}(engine, id, name, value);`,
      '});',
    ]),
    ...layer.settings.filter((s) => s.created.length === 0).map((s) => sentOnCreation(s, 'engine', 'id')),
  ];

  return [
    '  /** @internal Added to the engine with the values of its creation, then its settings */',
    '  attach(engine: Engine): void {',
    ...(layer.values ? [`    const values = this.${layer.values}();`] : []),
    `    const id = engine.${layer.add.name}(${layer.creation.map((value) => creationValue(value, creationOf)).join(', ')});`,
    '',
    ...(sends.length > 0
      ? ['    this.attachedAs(engine, id, () => {', ...sends.map((line) => `      ${line}`), '    });']
      : ['    this.attachedAs(engine, id);']),
    '  }',
    ...(layer.settings.some((s) => s.relink)
      ? [
          '',
          '  /** @internal On a new engine, what reads another layer sent again once every layer is there */',
          '  override relink(engine: Engine): void {',
          ...layer.settings.filter((s) => s.relink).map((s) => `    ${sentOnCreation(s, 'engine', 'this.id')}`),
          '  }',
        ]
      : []),
  ];
};

/** A map layer's file: its options, its class over the map's `Layer`, its settings sent by its converters */
const mapLayerFile = (api: Api, model: Model, layer: MapLayer, imports: Record<string, string>): string =>
  joined([
    `// ${HEADER}`,
    '/** A layer the map adds, declared in Rust: its options and its class, its settings kept and sent to the engine */',
    '',
    ...mapLayerImports(api, model, layer, imports, `${GENERATED}/${layer.file}`),
    '',
    ...mapLayerOptions(layer).flatMap((options) => mapLayerOptionsInterface(api, options)),
    ...layer.presets.flatMap((preset) => presetOf(preset, layer.options.name)),
    tsDoc(layer.doc),
    `export class ${layer.name} extends ${layer.base ?? 'Layer'} {`,
    ...creationField(api, layer),
    ...layer.entries.map((e) => `  private readonly ${e.name}: Map<string, ${e.value}>;`),
    ...layer.settings.flatMap((s) =>
      keptOf(s).flatMap(({ name, type }) => [tsDoc(keptDoc(s, name), '  '), `  private ${name}: ${type};`]),
    ),
    '',
    ...mapLayerConstructor(api, layer),
    ...layer.entries.flatMap((e) =>
      entriesMembers(
        e,
        `${kebab(layer.name)
          .replace(/-layer$/, '')
          .replaceAll('-', ' ')} layer`,
      ),
    ),
    ...layer.settings.flatMap((setting) => settingMembers(setting, 'this')),
    ...layer.calls.flatMap(callMembers),
    ...layer.waits.flatMap(waitMembers),
    ...layer.queries.flatMap(queryMembers),
    ...mapLayerCreation(layer),
    '}',
  ]);

/** GeoMap's methods adding the map layers, their credits (`credits`) shown while they are on the map */
const addMapLayers = (layers: MapLayer[]): string[] =>
  layers.flatMap((layer) => {
    const made = `new ${layer.name}(${[...layer.deps.map((d) => GIVEN[camel(d.name)] ?? 'this.host'), 'options'].join(', ')})`;
    const body = layer.credits
      ? [
          `    const layer = this.place(${made}, options.before);`,
          '',
          `    this.credit(layer, options.${camel(layer.credits)});`,
          '',
          '    return layer;',
        ]
      : [`    return this.place(${made}, options.before);`];

    const others = layer.adds.flatMap((add) => [
      tsDoc(add.doc, '  '),
      `  ${add.method}(options: ${add.options.name}): ${layer.name} {`,
      `    return this.place(new ${layer.name}(this.host, ${add.convert}(options)), options.before);`,
      '  }',
      '',
    ]);

    return [
      tsDoc(layer.doc, '  '),
      `  ${layer.method}(options: ${layer.options.name}): ${layer.name} {`,
      ...body,
      '  }',
      '',
      ...others,
    ];
  });

// ── What the map draws that is not a layer (the effects)

/** A scene object's file: its options, its class, given again to each new engine of its map */
const sceneObjectFile = (api: Api, object: SceneObject): string => {
  const { name, options, creation, settings } = object;
  const converters = settings.flatMap((s) => s.convert ?? []);
  const creationArgs = creation.map((c) => `this.options.${c.name}${c.default ? ` ?? ${c.default}` : ''}`);
  const sentTo = (s: LayerSetting, engine: string): string => sent(s, engine, 'this.#id', `this.#${s.name}`);
  const fromHere = importsFrom(`${GENERATED}/${object.file}`);

  return joined([
    `// ${HEADER}`,
    '/** What the map draws besides its layers, declared in Rust: its options and its class, its settings kept and sent to',
    ' * the engine, to each new one too */',
    '',
    ...(converters.length ? [`import { ${converters.join(', ')} } from '${fromHere(object.converters)}';`] : []),
    `import type { Engine } from '${fromHere('generated/wasm/isard_webgpu.js')}';`,
    `import type { InScene, SceneHost } from '${fromHere('map/in-scene.ts')}';`,
    '',
    tsDoc(options.doc),
    `export interface ${options.name} {`,
    ...(options.fields ?? []).flatMap((f) => [
      tsDoc(f.doc, '  '),
      `  ${camel(f.name)}${f.api.required ? '' : '?'}: ${fieldType(api, f).replace(/ \| undefined$/, '')};`,
    ]),
    '}',
    '',
    tsDoc(object.doc),
    `export class ${name} implements InScene {`,
    '  #engine: Engine | undefined;',
    '  #id = -1;',
    ...settings.map((s) => `  #${s.name}: ${s.type};`),
    '',
    `  /** @internal Made by \`map.${object.method}\` */`,
    '  constructor(',
    '    private readonly scene: SceneHost,',
    `    private readonly options: ${options.name},`,
    '  ) {',
    ...settings.map((s) => `    this.#${s.name} = ${startOf(s)};`),
    '  }',
    '',
    '  /** @internal */',
    '  attach(engine: Engine): void {',
    '    this.#engine = engine;',
    `    this.#id = engine.${object.add}(${creationArgs.join(', ')});`,
    // One shown by default is so in the engine at once: only hidden is it told
    ...settings.map((s) => `    ${s.default === 'true' ? `if (!this.#${s.name}) ` : ''}${sentTo(s, 'engine')};`),
    '  }',
    '',
    '  /** @internal */',
    '  drop(): void {',
    '    this.#engine = undefined;',
    '  }',
    '',
    ...settings.flatMap((s) => [
      tsDoc(s.doc, '  '),
      `  get ${s.name}(): ${s.type} {`,
      `    return this.#${s.name};`,
      '  }',
      '',
      tsDoc(s.doc, '  '),
      `  ${s.setter}(${s.param}: ${s.type}): void {`,
      `    this.#${s.name} = ${s.param};`,
      `    if (this.#engine) ${sentTo(s, 'this.#engine')};`,
      '    this.scene.requestRender();',
      '  }',
      '',
    ]),
    '  remove(): void {',
    `    this.#engine?.${object.remove}(this.#id);`,
    '    this.#engine = undefined;',
    '    this.scene.forget(this);',
    '    this.scene.requestRender();',
    '  }',
    '}',
  ]);
};

/** GeoMap's methods adding the scene objects */
const addSceneObjects = (objects: SceneObject[]): string[] =>
  objects.flatMap(({ name, doc, method, options }) => [
    tsDoc(doc, '  '),
    `  ${method}(options: ${options.name}): ${name} {`,
    `    return this.addToScene(new ${name}(this.scene, options));`,
    '  }',
    '',
  ]);

// ── Settings

/** A setting's TypeScript type: its `ts`, else its Rust type's */
const settingType = (api: Api, s: Setting): string => s.ts ?? tsType(api, s.field.type);

/** A setting's engine call with its `value`, by default the one kept: as it is, its elements (`spread`), or what `args`
 * makes of it */
const settingCall = (s: Setting, value = `this.settings.${s.spread ?? s.store}`): string => {
  if (s.args) return `this.engine.${s.engine}(...${s.args}(${value}))`;

  return `this.engine.${s.engine}(${s.spread ? '...' : ''}${value})`;
};

/** Whether a setting is an object the engine takes as it is, the map's copy of it then its own */
const keepsCopy = (api: Api, s: Setting): boolean =>
  !s.convert && !s.args && !s.spread && !/^(boolean|number|string)\b/.test(settingType(api, s));

/** What a setting's setter does with the value given: the engine first, which throws on a value it refuses, then the
 * settings, so that a new engine is never given a value refused. One kept in a part of what the engine takes (a bound
 * of `zoomRange`) goes there first, the call reading the whole. An object given to the engine as it is, is kept as a
 * copy (`keptCopy`): what the caller does with its own later is not the map's */
const settingSet = (api: Api, s: Setting): string[] => {
  const store = `this.settings.${s.store}`;
  const converted = s.convert ? `${s.convert}(${s.name})` : s.name;

  if (s.spread && s.spread !== s.store) return [`${store} = ${converted};`, `${settingCall(s)};`];
  if (!s.convert) {
    return [`${settingCall(s, s.name)};`, `${store} = ${keepsCopy(api, s) ? `keptCopy(${s.name})` : s.name};`];
  }

  return [`const kept = ${converted};`, '', `${settingCall(s, 'kept')};`, `${store} = kept;`];
};

/** GeoMap's setters and getters of the settings */
const settingMethods = (api: Api, settings: Setting[]): string[] =>
  settings.flatMap((s) => {
    const type = settingType(api, s);
    const getter = s.getter
      ? [tsDoc(s.field.doc, '  '), `  ${s.getter}(): ${type} {`, `    return this.settings.${s.store};`, '  }', '']
      : [];

    return [
      tsDoc(s.field.doc, '  '),
      `  ${s.setter}(${s.name}: ${type}): void {`,
      ...settingSet(api, s).map((line) => line && `    ${line}`),
      '    this.requestRender();',
      '  }',
      '',
      ...getter,
    ];
  });

/** The settings given again to a new engine (at its creation, after a GPU loss), each engine call once */
const settingsSent = (settings: Setting[]): string[] => {
  const calls = [...new Set(settings.map((s) => settingCall(s)))];

  return [
    '  /** @internal Gives a new engine the settings kept: at its creation, after a GPU loss */',
    '  protected sendSettings(): void {',
    ...calls.map((call) => `    ${call};`),
    '  }',
    '',
  ];
};

/** A map method's call: an SDK's function given the map first, the map's own method, or the engine's or model's */
const mapMethodCall = (m: MapMethod): string => {
  const values = m.params.map((p) => (p.spread ? `...${p.name}` : p.name));

  if (m.on === 'function') return `${m.call}(${['this.host', ...values, ...(m.args ? [m.args] : [])].join(', ')})`;
  if (m.on === 'map') return `this.${m.call}(${values.join(', ')})`;

  return `this.${m.on}.${m.call}(${values.join(', ')})`;
};

/** The converters of the map methods' results (`convert`), from `map/readings.ts` */
const readingsImport = (methods: MapMethod[]): string[] => {
  const readings = [...new Set(methods.flatMap((m) => (m.convert ? [m.convert] : [])))].sort();

  return readings.length ? [`import { ${readings.join(', ')} } from '../map/readings.ts';`] : [];
};

/** GeoMap's methods that are one call each (its camera's to the engine, its time's to the map module's object, its
 * relief's to its own internal method): the values passed on as they are; a change of the map module's object tells
 * what it changed (`changed`) */
const mapMethodsOf = (methods: MapMethod[]): string[] =>
  methods.flatMap((m) => {
    if (m.kept) return keptMethod(m, m.kept);

    const params = m.params
      .map((p) => {
        // An object's type said with its default; a number's, a boolean's read from it
        if (p.default) return p.default === '{}' ? `${p.name}: ${p.type} = {}` : `${p.name} = ${p.default}`;

        return `${p.name}${p.optional ? '?' : ''}: ${p.type}`;
      })
      .join(', ');
    const call = mapMethodCall(m);
    const change = m.on === 'model' ? `this.changed(${call})` : call;
    const result = m.convert ? `${m.convert}(${call})` : call;
    const body = m.returns ? `return ${result}` : change;

    const generics = m.generics ? `<${m.generics}>` : '';

    return [
      tsDoc(m.doc, '  '),
      `  ${m.name}${generics}(${params}): ${m.returns ?? 'void'} {`,
      `    ${body};`,
      '  }',
      '',
    ];
  });

/** A kept value's type: what its method takes, or undefined before it is called */
const keptType = (m: MapMethod): string => {
  const type = m.params[0]?.type ?? 'never';

  return type.endsWith('| undefined') ? type : `${type} | undefined`;
};

/** A kept value as its engine call takes it: as it is, or as the function `args` makes it */
const keptArgs = (m: MapMethod, value: string): string => (m.args ? `...${m.args}(${value})` : value);

/** A map method whose value the map keeps (`kept`): given to the engine, which may refuse it (nothing kept then),
 * kept for a new engine (`sendKept`) as a copy (what the caller does with its object later is not the map's), then
 * told to the map's own method (`companion`); its getter (`getter`) */
const keptMethod = (m: MapMethod, kept: string): string[] => {
  const [value] = m.params;

  if (!value) return [];

  return [
    tsDoc(m.doc, '  '),
    `  ${m.name}(${value.name}: ${value.type}): void {`,
    `    this.engine.${m.call}(${keptArgs(m, value.name)});`,
    `    this.kept.${kept} = keptCopy(${value.name});`,
    ...(m.companion ? [`    this.${m.companion}(this.kept.${kept});`] : []),
    '  }',
    '',
    ...(m.getter
      ? [
          `  /** What \`${m.name}\` was last given */`,
          `  ${m.name.replace(/^set/, 'get')}(): ${keptType(m)} {`,
          `    return this.kept.${kept};`,
          '  }',
          '',
        ]
      : []),
  ];
};

/** The kept values of the map methods (`kept`): the map's field holding them, and the method sending each to the
 * engine again (a new engine, after a GPU loss) */
const keptValues = (methods: MapMethod[]): string[] => {
  const kept = methods.flatMap((m) => (m.kept ? [{ m, field: m.kept }] : []));

  if (kept.length === 0) return [];

  return [
    '  /** @internal What the kept map methods were last given, by their field */',
    `  private readonly kept: { ${kept.map(({ m, field }) => `${field}?: ${keptType(m)}`).join('; ')} } = {};`,
    '',
    '  /** @internal Gives the engine again what the kept map methods were last given: a new engine. One it refuses (set',
    '   * while the GPU was lost, with no engine to refuse it) is told to `refused` and no longer kept, the others given */',
    '  protected sendKept(refused: (error: unknown) => void): void {',
    ...kept.flatMap(({ m, field }) => [
      '    try {',
      `      this.engine.${m.call}(${keptArgs(m, `this.kept.${field}`)});`,
      '    } catch (error) {',
      `      this.kept.${field} = undefined;`,
      ...(m.companion ? [`      this.${m.companion}(undefined);`] : []),
      '      refused(error);',
      '    }',
    ]),
    '  }',
    '',
  ];
};

/** The classes of `[imports]` that the map methods take or return
 * (`VectorTiles`, `FollowedWfs`), imported as types */
const returnedImports = (model: Model, imports: Record<string, string>): string[] =>
  Object.keys(imports)
    .filter((type) =>
      model.mapMethods.some((m) =>
        new RegExp(`\\b${type}\\b`).test([m.returns ?? '', ...m.params.map((p) => p.type)].join(' ')),
      ),
    )
    .map((type) => `import type { ${type} } from '${relativeImport(MAP, imports[type] ?? '')}';`);

/** The map's own methods the kept map methods tell their value (`companion`), written in map.ts */
const companionsOf = (methods: MapMethod[]): string[] =>
  methods.flatMap((m) =>
    m.companion
      ? [
          `  /** @internal \`${m.name}\`'s value once the engine has it: the page's side */`,
          `  protected abstract ${m.companion}(${m.params.map((p) => `${p.name}: ${p.type}`).join(', ')}): void;`,
        ]
      : [],
  );

/** GeoMap's base: the methods of both patterns, over the few members of the map they use (`map.ts` extends it) */
const mapFile = (model: Model, imports: Record<string, string>): string => {
  const layers = model.featureLayers;
  const converters = [
    ...new Set(model.settings.flatMap((s) => [s.convert, s.args]).filter((c) => c !== undefined)),
  ].sort();
  const methods = [
    ...addMethods(layers),
    ...addMapLayers(model.mapLayers),
    ...addSceneObjects(model.sceneObjects),
    ...settingMethods(model.api, model.settings),
    ...mapMethodsOf(model.mapMethods),
  ];
  const body = methods.join('\n');
  // The objects and unions its methods take or return: those of the layers' files are theirs
  // A type is named by the code: a documentation's word is not one (`Point`)
  const code = body.replace(/\/\*[\s\S]*?\*\//g, '');
  const objects = declaredTypes(model.api, model)
    .filter((i) => fileOf(i) === TYPES)
    .map(typeName)
    .filter((name) => new RegExp(`\\b${name}\\b`).test(code))
    .sort();
  // The map's own methods the generated ones call (`send`), written in map.ts
  const sent = model.mapMethods
    .filter((m) => m.on === 'map')
    .flatMap((m) => [
      `  /** @internal What \`${m.name}\` does, the page's side taking part */`,
      `  protected abstract ${m.call}${m.generics ? `<${m.generics}>` : ''}(${m.params.map((p) => `${p.name}: ${p.type}`).join(', ')}): ${m.returns ?? 'void'};`,
    ]);

  return joined([
    `// ${HEADER}`,
    "/** GeoMap's methods made from the Rust declarations: the feature layers it adds, its settings' setters and getters, its camera */",
    '',
    'import {',
    ...layers
      .filter((l) => !l.file)
      .flatMap((l) => [`  ${l.layer},`, `  type ${l.options.name},`])
      .sort(),
    "} from './data/features.ts';",
    ...layers.filter((l) => l.file).map((l) => `import { ${l.layer}, type ${l.options.name} } from './${l.file}';`),
    "import type { Layer } from '../layers/layers.ts';",
    // Each map layer's class and options, and the converters of its other methods' options (`adds`)
    ...model.mapLayers.flatMap((l) => {
      const types = [l.options, ...l.adds.map((a) => a.options)].map((o) => `type ${o.name}`);
      const converters = l.adds.map((a) => a.convert);

      return [
        `import { ${[l.name, ...types].join(', ')} } from './${l.file}';`,
        ...(converters.length ? [`import { ${converters.join(', ')} } from '../${l.converters}';`] : []),
      ];
    }),
    ...model.sceneObjects.map((o) => `import { ${o.name}, type ${o.options.name} } from './${o.file}';`),
    ...(model.sceneObjects.length ? ["import type { InScene, SceneHost } from '../map/in-scene.ts';"] : []),
    ...new Set(
      model.mapMethods.filter((m) => m.on === 'function').map((m) => `import { ${m.call} } from '../${m.from}';`),
    ),
    ...new Set(
      model.mapMethods.filter((m) => m.kept && m.args).map((m) => `import { ${m.args} } from '../${m.from}';`),
    ),
    ...(model.mapMethods.some((m) => m.kept) || model.settings.some((s) => keepsCopy(model.api, s))
      ? ["import { keptCopy } from '../map/kept.ts';"]
      : []),
    // The classes the functions' results name, from wasm-facade.toml's [imports]
    ...returnedImports(model, imports),
    ...dependencyImports(imports, MAP, layers),
    `import { ${[...converters, 'type Settings'].join(', ')} } from '../settings.ts';`,
    ...readingsImport(model.mapMethods),
    ...(/\bLonLat\b/.test(body) ? ["import type { LonLat } from '../geodesy/lon-lat.ts';"] : []),
    ...(/\bProperties\b/.test(body) ? ["import type { Properties } from '../util/geojson.ts';"] : []),
    `import type { ${objects.join(', ')} } from './types.ts';`,
    "import type { MapModel } from './wasm/isard_map.js';",
    "import type { Engine } from './wasm/isard_webgpu.js';",
    '',
    '/** What `GeoMap` gives its generated methods: its settings, its engine, its map kept across engines, a frame, a',
    " * layer's place, itself */",
    'export abstract class GeoMapApi {',
    '  /** @internal */',
    '  protected abstract readonly settings: Settings;',
    '  /** @internal */',
    '  abstract get engine(): Engine;',
    "  /** @internal The map module's object: its layers' order, its clock, its sun, kept across its engines */",
    '  protected abstract readonly model: MapModel;',
    '  /** @internal What a change of `model` changed (its bits: 1 the time, 2 the sun), told to the page */',
    '  protected abstract changed(changes: number): void;',
    '  abstract requestRender(): void;',
    '  /** @internal Refuses what would add a layer to a destroyed map, or under one that is not on the map */',
    '  protected abstract checkPlace(before: Layer | undefined): void;',
    '  /** @internal The place of a layer the engine has just created in the drawing order: under `before`, or on top */',
    '  protected abstract putInOrder(layer: Layer, before: Layer | undefined): void;',
    "  /** @internal A layer's credits (HTML), shown by the attribution control while it is on the map; none: nothing */",
    '  protected abstract credit(layer: Layer, credit: string | undefined): void;',
    '  /** @internal The map itself, as a GeoMap: what the layers it makes take first (their `deps`) */',
    '  protected abstract get host(): GeoMap;',
    ...(model.sceneObjects.length
      ? [
          '  /** @internal What the scene objects it makes ask of it */',
          '  protected abstract readonly scene: SceneHost;',
          '  /** @internal A scene object given to the engine, and to each new one */',
          '  protected abstract addToScene<T extends InScene>(item: T): T;',
        ]
      : []),
    ...sent,
    ...companionsOf(model.mapMethods),
    '',
    "  /** @internal Creates a layer in the engine (the layer's own `attach`), then gives it its place. One whose creation",
    "   * throws is not kept: its companions (the layer of its mask's polygons, on the map before it) removed, what it",
    '   * started ended */',
    '  protected place<L extends Layer>(layer: L, before: Layer | undefined): L {',
    '    this.checkPlace(before);',
    '    try {',
    '      layer.attach(this.engine);',
    '    } catch (error) {',
    '      layer.companions.forEach((companion) => {',
    '        companion.remove();',
    '      });',
    '      layer.end();',
    '      throw error;',
    '    }',
    '    this.putInOrder(layer, before);',
    '',
    '    return layer;',
    '  }',
    '',
    ...keptValues(model.mapMethods),
    ...settingsSent(model.settings),
    ...methods,
    '}',
  ]);
};

/** A setting's live option: given as it is when it may be undefined (removed then), else its default when left out */
const liveSetting = (s: Setting): string => {
  if (s.ts?.endsWith('| undefined')) return `  ${s.name}: (map, o) => map.${s.setter}(o.${s.name}),`;
  if (s.default === undefined)
    return `  ${s.name}: (map, o) => {\n    if (o.${s.name} !== undefined) map.${s.setter}(o.${s.name});\n  },`;

  return `  ${s.name}: (map, o) => map.${s.setter}(o.${s.name} ?? ${s.default}),`;
};

/** The options the bindings take again: each setting's setter, its default when the option is left out; each map
 * method's option (`option`), left out when undefined unless the method takes undefined */
const liveOptionsFile = (settings: Setting[], methods: MapMethod[]): string =>
  joined([
    `// ${HEADER}`,
    "/** The settings' options a map takes again after its creation (`map/live-options.ts` takes them in) */",
    '',
    "import type { GeoMap } from '../../map.ts';",
    "import type { GeoMapOptions } from '../../types.ts';",
    "import type { GeoMapSettings } from '../types.ts';",
    '',
    'export const LIVE_SETTINGS: { [K in keyof GeoMapSettings]: (map: GeoMap, options: GeoMapOptions) => void } = {',
    ...settings.map((s) => liveSetting(s)),
    ...optionMethods(methods).map(({ m, option }) =>
      m.params[0]?.type.includes('undefined')
        ? `  ${option}: (map, o) => map.${m.name}(o.${option}),`
        : `  ${option}: (map, o) => {\n    if (o.${option} !== undefined) map.${m.name}(o.${option});\n  },`,
    ),
    '};',
  ]);

/** The map methods the bindings call again when their option changes */
const optionMethods = (methods: MapMethod[]): { m: MapMethod; option: string }[] =>
  methods.flatMap((m) => (m.option ? [{ m, option: m.option }] : []));

/** The field telling an interface apart in the union of objects it is a variant of (`api(union, tag = "shape")`,
 * serde's `tag`: `shape: 'box'`), if it is one */
const tagOf = (api: Api, declared: Interface): { field: string; value: string } | undefined =>
  namedUnions(api).flatMap((union) => {
    const field = text(union.api.tag);
    const at = (union.variants ?? []).findIndex((v) => v.fields?.length === 1 && v.fields[0]?.type === declared.name);
    const value = variantsOf(union)[at];

    return field && value ? [{ field, value }] : [];
  })[0];

/**
 * A struct the methods take as an object (`keywords`, `interface`) as a TypeScript interface: its flattened structs
 * extended, a field optional where it is an `Option` unless `required`, its type its `ts` when it says one
 */
const interfaceOf = (api: Api, declared: Interface): string[] => {
  const fields = declared.fields ?? [];
  const tag = tagOf(api, declared);
  const generics = text(declared.api.generics);
  // A flattened struct is extended: as its `ts` says where it is not taken whole (`CameraTarget`)
  const parents = fields.filter((f) => f.api.flatten).map((f) => text(f.api.ts) ?? f.type);
  // A field `internal` is the page's to the engine (a COG source's loader), not the user's
  const own = fields.filter((f) => !f.api.flatten && f.api.internal !== true);

  return [
    tsDoc(declared.doc),
    `export interface ${declared.name}${generics ? `<${generics}>` : ''}${parents.length ? ` extends ${parents.join(', ')}` : ''} {`,
    ...(tag ? [`  ${tag.field}: '${tag.value}';`] : []),
    ...own.flatMap((f) => {
      const option = /^Option<(.*)>$/.exec(f.type);
      const type = text(f.api.ts) ?? tsType(api, option?.[1] ?? f.type);
      // A list left out is empty (serde's default)
      const optional = (option !== null || f.type.startsWith('Vec<')) && f.api.required !== true;

      // Optional, undefined too, as the SDK's hand-written objects are (`exactOptionalPropertyTypes`)
      const alone = type.includes('=>') ? `(${type})` : type;
      const written = optional && type !== 'unknown' && !type.endsWith('| undefined') ? `${alone} | undefined` : type;

      return [tsDoc(f.doc, '  '), `  ${text(f.api.name) ?? camel(f.name)}${optional ? '?' : ''}: ${written};`];
    }),
    '}',
  ];
};

/**
 * A map's description (`api(description)`, isard_map's `map::api::DescriptionKey`): the options of `GeoMap.create`
 * its keys name, documented there; its JSON Schema is made from it (scripts/build/api/schema.ts)
 */
const descriptionOf = (api: Api): string[] => {
  const declared = api.items.find((item) => item.kind === 'enum' && item.api.description);

  if (!declared) return [];

  const keys = (declared.variants ?? []).map((v) => `'${lowerFirst(v.name)}'`);

  return [
    '',
    "/** A map described in JSON: its scene, its camera, its layers (`map.load`'s descriptions), its controls; `$schema`,",
    ' * the schema an editor checks it with (`https://unpkg.com/isard/dist/map.schema.json`), unread by the map */',
    `export type MapDescription = { $schema?: string } & Pick<GeoMapOptions, ${keys.join(' | ')}>;`,
  ];
};

/** The SDK's types the interfaces name (`types = "<module>: A, B; …"`), imported once each, from the file `from` */
const interfaceImports = (from: string, interfaces: Interface[]): string[] => {
  const byModule = new Map<string, Set<string>>();

  interfaces.forEach((declared) => {
    (text(declared.api.types) ?? '')
      .split(';')
      .filter((group) => group.trim())
      .forEach((group) => {
        const [module = '', names = ''] = group.split(':').map((part) => part.trim());
        const kept = byModule.get(module) ?? new Set<string>();

        names.split(',').forEach((name) => {
          kept.add(name.trim());
        });
        byModule.set(module, kept);
      });
  });

  return [...byModule].map(
    ([module, names]) => `import type { ${[...names].join(', ')} } from '${importsFrom(from)(module)}';`,
  );
};

/** A named union: its variants' types where they say one (`ts`: GeoJSON, a GeoArrow table, a template of texts as
 * `\`EPSG:326\${number}\``) or carry one value (`Enabled(bool)`: `boolean`), else their names as strings (`Globe` beside
 * `Conic(ConicProjection)`: `'globe' | ConicProjection`) */
const unionOf = (api: Api, declared: Declared): string => {
  const variants = declared.variants ?? [];

  if (isTypedUnion(declared)) {
    const names = variantsOf(declared);

    return variants
      .map((v, at) => {
        const [value, ...more] = v.fields ?? [];

        if (more.length > 0) throw new Error(`api: ${declared.name}::${v.name} carries more than one value`);

        return text(v.api?.ts) ?? (value ? tsType(api, value.type) : `'${names[at]}'`);
      })
      .join(' | ');
  }

  return variantsOf(declared)
    .map((name) => `'${name}'`)
    .join(' | ');
};

/** The hand-written types the objects' fields and the unions name (their `ts`), and where they come from */
const HAND_WRITTEN_TYPES: Record<string, string> = {
  LonLat: 'geodesy/lon-lat.ts',
  CrsLike: 'generated/geodesy/geodesy.ts',
  Geometry: 'util/geojson.ts',
  Feature: 'util/geojson.ts',
  FeatureData: 'util/geojson.ts',
  Properties: 'util/geojson.ts',
  GeoArrowTable: 'data/geoarrow.ts',
  Ramp: 'util/color.ts',
  Size: 'data/features.ts',
  TileMatrixSet: 'generated/services/services.ts',
};

/** The imports, from the file `from`, of the hand-written types the objects' fields and the unions name, one line per
 * module */
const handWrittenImports = (
  from: string,
  interfaces: Interface[],
  unions: Declared[],
  functions: Declared[],
): string[] => {
  const named = [
    ...interfaces.flatMap((i) => (i.fields ?? []).map((f) => text(f.api.ts) ?? '')),
    ...unions.flatMap((u) => [text(u.api.generics) ?? '', ...(u.variants ?? []).map((v) => text(v.api?.ts) ?? '')]),
    ...functions.flatMap((c) => (c.params ?? []).map((p) => text(p.api?.ts) ?? '')),
  ].join(' ');
  const byPath = new Map<string, string[]>();

  Object.entries(HAND_WRITTEN_TYPES)
    .filter(([name]) => new RegExp(`\\b${name}\\b`).test(named))
    .forEach(([name, path]) => {
      byPath.set(path, [...(byPath.get(path) ?? []), name]);
    });

  return [...byPath].map(([path, names]) => `import type { ${names.join(', ')} } from '${importsFrom(from)(path)}';`);
};

/** The file a declared type is written in (`file`: one a worker reads without the map's types), else
 * `generated/types.ts` */
const TYPES = `${GENERATED}/types.ts`;
const fileOf = (declared: Declared): string => {
  const file = text(declared.api.file);

  return file ? `${GENERATED}/${file}` : TYPES;
};

/** A named union as a type: its type parameters (`generics`), its variants */
const unionType = (api: Api, declared: Declared): string[] => {
  const generics = text(declared.api.generics);

  return [
    '',
    tsDoc(declared.doc),
    `export type ${declared.name}${generics ? `<${generics}>` : ''} = ${unionOf(api, declared)};`,
  ];
};

/** A function the page gives (`api(callback = "<its type>")`) as a type: its values (a list of numbers a typed array,
 * the engine's batch), what it returns, a promise where it is `async` */
const callbackType = (api: Api, declared: Declared): string[] => {
  const params = (declared.params ?? []).map((p) => `${camel(p.name)}: ${text(p.api?.ts) ?? tsType(api, p.type)}`);
  const returned = declared.returns ? tsType(api, declared.returns) : 'void';

  return [
    '',
    tsDoc(declared.doc),
    `export type ${typeName(declared)} = (${params.join(', ')}) => ${declared.async ? `Promise<${returned}>` : returned};`,
  ];
};

/** The structs named in TypeScript as another type (`api(alias = "[x: number, y: number]")`: a pair of numbers the
 * page gives as an array) */
const aliases = (api: Api): Declared[] =>
  api.items.filter((item) => item.kind === 'struct' && typeof item.api.alias === 'string');

const aliasType = (declared: Declared): string[] => [
  '',
  tsDoc(declared.doc),
  `export type ${declared.name} = ${String(declared.api.alias)};`,
];

/** The name of a declared type: a callback's its `callback`, the others' their Rust name */
const typeName = (declared: Declared): string =>
  declared.kind === 'function' ? String(declared.api.callback) : declared.name;

/** The types declared, wherever they are written: the named unions, the callbacks, the interfaces */
const declaredTypes = (api: Api, model: Model): Declared[] => [
  ...namedUnions(api),
  ...aliases(api),
  ...callbacks(api),
  ...model.interfaces,
];

/** The declared types written in a file: the imports of the hand-written types they name, of the others, then their
 * declarations */
const typesIn = (api: Api, model: Model, path: string): { handWritten: string[]; others: string[]; body: string[] } => {
  const unions = namedUnions(api).filter((d) => fileOf(d) === path);
  const functions = callbacks(api).filter((d) => fileOf(d) === path);
  const interfaces = model.interfaces.filter((d) => fileOf(d) === path);
  const body = [
    ...unions.flatMap((d) => unionType(api, d)),
    ...aliases(api)
      .filter((d) => fileOf(d) === path)
      .flatMap(aliasType),
    ...functions.flatMap((d) => callbackType(api, d)),
    ...interfaces.flatMap((d) => ['', ...interfaceOf(api, d)]),
  ];

  return {
    handWritten: handWrittenImports(path, interfaces, unions, functions),
    others: [
      ...interfaceImports(path, interfaces),
      ...otherFileImports(path, declaredTypes(api, model), body.join('\n')),
    ],
    body,
  };
};

/** The imports, from the file `from`, of the declared types written in other files (`file`) that `body` names */
const otherFileImports = (from: string, declared: Declared[], body: string): string[] => {
  const byFile = new Map<string, string[]>();

  // A type is named by the code: a documentation's word is not one (`Point`)
  const code = body.replace(/\/\*[\s\S]*?\*\//g, '');

  declared
    .filter((d) => fileOf(d) !== from && new RegExp(`\\b${typeName(d)}\\b`).test(code))
    .forEach((d) => {
      byFile.set(fileOf(d), [...(byFile.get(fileOf(d)) ?? []), typeName(d)]);
    });

  return [...byFile].map(
    ([file, names]) => `import type { ${names.join(', ')} } from '${relativeImport(from, file)}';`,
  );
};

/** The types declared to be written in a file of their own (`file`), each such file: its unions, callbacks and
 * interfaces */
const ownTypeFiles = (api: Api, model: Model): Output[] => {
  const files = [...new Set(declaredTypes(api, model).map(fileOf))].filter((file) => file !== TYPES);

  return files.map((path) => {
    const { handWritten, others, body } = typesIn(api, model, path);

    return {
      path,
      text: joined([
        `// ${HEADER}`,
        "/** Types made from the Rust declarations, in a module of their own: a worker reads them without the map's */",
        '',
        ...handWritten,
        ...others,
        ...body,
      ]),
    };
  });
};

/** A host's events, whichever modules declare them (the map's: its time's, its camera's, its pointer's), as one
 * interface: named by the first declaration that says so (`name = "MapEvents"`), documented by it */
export const hostEvents = (api: Api): HostEvents[] => {
  const byHost = new Map<string, HostEvents>();

  events(api).forEach((declared) => {
    const kept = byHost.get(declared.host);
    const named = text(api.items.find((item) => item.kind === 'enum' && item.name === declared.enum)?.api.name);

    byHost.set(
      declared.host,
      kept
        ? {
            ...kept,
            name: named ?? kept.name,
            doc: named ? declared.doc : kept.doc,
            events: [...kept.events, ...declared.events],
          }
        : { ...declared, name: named ?? declared.name },
    );
  });

  return [...byHost.values()];
};

/** The map's options of the settings (`GeoMapOptions` extends them), the objects its methods take (the camera's), the
 * enums named as types (`api(union)`), the functions the page gives (`api(callback)`) */
const typesFile = (api: Api, model: Model): string => {
  const { handWritten, others, body } = typesIn(api, model, TYPES);

  return joined([
    `// ${HEADER}`,
    "/** Types made from the Rust declarations: the map's settings (`GeoMapOptions` extends them), the",
    " * objects the map's methods take and return (its camera's), a map's description */",
    '',
    ...handWritten,
    ...others,
    '',
    'export interface GeoMapSettings {',
    ...model.settings.flatMap((s) => {
      const type = settingType(api, s);

      return [
        tsDoc(s.field.doc, '  '),
        `  ${s.name}?: ${type.endsWith('| undefined') ? type : `${type} | undefined`};`,
      ];
    }),
    ...optionMethods(model.mapMethods).flatMap(({ m, option }) => [
      tsDoc(`At creation, then each time it changes in the bindings: \`${m.name}\``, '  '),
      `  ${option}?: ${(m.params[0]?.type ?? 'never').replace(' | undefined', '')};`,
    ]),
    '}',
    ...descriptionOf(api),
    ...body,
    ...hostEvents(api).flatMap((host) => [
      '',
      tsDoc(host.doc),
      `export interface ${host.name} {`,
      ...host.events.flatMap((e) => [
        tsDoc(e.doc, '  '),
        `  ${e.name}: ${e.ts ?? (e.payload ? tsType(api, e.payload) : 'undefined')};`,
      ]),
      '}',
    ]),
  ]);
};

// ── Known vector styles

interface KnownStyles {
  credits: Record<string, { doc: string; html: string }>;
  styles: Record<string, { doc: string; credits: string; urls: Record<string, string> }>;
  basemaps: Record<string, [string, string]>;
}

/** A key of an object literal: bare when it is an identifier, quoted else */
const key = (name: string): string => (/^[A-Za-z_$][\w$]*$/.test(name) ? name : `'${name}'`);

/**
 * The SDK's constants of the known vector styles (`generated/cartography/vectortiles/styles.ts`): their credits, the
 * styles by group, the vector basemaps by name and `styleAttribution`, from the data file the Rust reads too
 */
const stylesFile = (known: KnownStyles): string =>
  joined([
    `// Made by \`bun run api\` from ${KNOWN_STYLES}: not to edit`,
    "import type { Style } from '../../../style/style.ts';",
    '',
    ...Object.entries(known.credits).flatMap(([name, { doc, html }]) => [
      tsDoc(doc),
      `export const ${name} = ${JSON.stringify(html)};`,
      '',
    ]),
    ...Object.entries(known.styles).flatMap(([name, { doc, urls }]) => [
      tsDoc(doc),
      `export const ${name} = {`,
      ...Object.entries(urls).map(([style, url]) => `  ${key(style)}: ${JSON.stringify(url)},`),
      '} as const;',
      '',
    ]),
    '/** Vector basemaps by name (see `BasemapName`) */',
    'export const VECTOR_BASEMAPS = {',
    ...Object.entries(known.basemaps).map(([name, [group, style]]) => `  ${key(name)}: ${group}.${key(style)},`),
    '} as const;',
    '',
    `/** The credits of a known style: ${Object.keys(known.styles).join(', ')} */`,
    'export const styleAttribution = (style: string | Style): string | undefined => {',
    "  if (typeof style !== 'string') return undefined;",
    ...Object.entries(known.styles).map(
      ([name, { credits }]) => `  if (Object.values(${name}).some((s) => s === style)) return ${credits};`,
    ),
    '',
    '  return undefined;',
    '};',
  ]);

export const typescript: Target = {
  name: 'typescript',
  outputs: ({ api, config }): Output[] => {
    const model = modelOf(api);
    const known: KnownStyles = JSON.parse(readFileSync(join(config.root, KNOWN_STYLES), 'utf8'));

    return [
      { path: FEATURES, text: featuresFile(api, model.featureLayers, model.featureLayerMethods, config.imports) },
      { path: FEATURE_TABLES, text: featureTablesFile(model.featureLayers) },
      { path: DESCRIPTIONS, text: descriptionsFile(model.featureLayers, model.mapLayers) },
      ...model.featureLayers
        .filter((l) => l.file)
        .map((l) => ({ path: `${GENERATED}/${l.file}`, text: ownFeatureLayerFile(api, model, l, config.imports) })),
      { path: MAP, text: mapFile(model, config.imports) },
      { path: `${GENERATED}/map/live-options.ts`, text: liveOptionsFile(model.settings, model.mapMethods) },
      { path: TYPES, text: typesFile(api, model) },
      ...ownTypeFiles(api, model),
      { path: STYLES, text: stylesFile(known) },
      ...model.mapLayers.map((layer) => ({
        path: `${GENERATED}/${layer.file}`,
        text: mapLayerFile(api, model, layer, config.imports),
      })),
      ...model.sceneObjects.map((object) => ({
        path: `${GENERATED}/${object.file}`,
        text: sceneObjectFile(api, object),
      })),
      ...(model.layers.length ? [{ path: VECTORS, text: vectorsFile(api, model.layers, config.imports) }] : []),
      ...model.layerGroups.map((group) => ({ path: `${GENERATED}/${group.file}`, text: layerGroupFile(api, group) })),
    ];
  },
};

export default typescript;
