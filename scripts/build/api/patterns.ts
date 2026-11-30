/**
 * The patterns of the public API: what the declarations describe, in the terms the targets write them in. A pattern
 * reads the declarations carrying its keys; a target writes each pattern it knows.
 *
 * - feature layer: a class with `method` (lines, circles, fills): what its constructor takes first (`deps`), its
 *   options and style, its creation's options, the engine's calls adding and replacing its geometry, the engine calls
 *   of its fields
 * - setting: a field of a struct with `settings` (the camera's limits, the background): a setter, a getter where the
 *   map keeps the value as given, the engine's call, the option the bindings take again
 * - service: a `function` of the services module (`module = "services"`) reading an answer, the SDK's function `name`:
 *   the module's function writing its requests (`ask`) and its parameters (those marked `option` in its options at
 *   their `default`), how the answer crosses (`encoding`), the record it returns; and the records and unions those name
 */

import type { Context, Output } from 'wasm-facade';
import {
  type Api,
  type Call,
  camel,
  type Declared,
  type Field,
  lowerFirst,
  type Param,
  structOf,
  text,
  upperFirst,
} from './model.ts';

/** What a class's constructor takes first (`deps = "map: GeoMap"`): a name and its TypeScript type */
export interface Dependency {
  name: string;
  type: string;
}

export interface FeatureLayer {
  /** Its class's documentation, and what its constructor takes before its options */
  doc: string;
  deps: Dependency[];
  options: Declared;
  style: Declared;
  /** The style every feature layer shares (`flatten`), and the style's own fields */
  base: Declared | undefined;
  own: Field[];
  /** The options of its creation, kept by the layer (`option`) */
  creation: Field[];
  /** Its class, the map's method adding it, `map.add`'s type */
  layer: string;
  method: string;
  kind: string;
  /** The geometry its data is read as (the converter giving the engine's arrays) */
  rows: string;
  add: Call & { name: string };
  set: Call & { name: string };
}

export interface Setting {
  field: Field;
  /** Its name in TypeScript (`maxPitch`), its setter's and getter's (`setMaxPitch`, `getMaxPitch`) */
  name: string;
  setter: string;
  getter: string | undefined;
  /** Where the map keeps it (`settings.<store>`), the engine's call and the settings it takes (`spread`) */
  store: string;
  engine: string;
  spread: string | undefined;
  /** The converter of the value kept (`rgb`), its default as the bindings take the option again */
  convert: string | undefined;
  default: string | undefined;
}

/** How a service's answer crosses from the module: its records' numbers in one `Float64Array` and their texts joined
 * (`records`: a list of flat records; `record`: one record, its fixed fields then its one list of points), numbers
 * alone (`numbers`, the answers' joined), or JSON (`json`: a record that nests) */
export type Encoding = 'records' | 'record' | 'numbers' | 'json';

/** A service of the SDK: the module's function writing its requests and the one reading each answer */
export interface ModuleFunction {
  /** The module's function reading an answer, its documentation the SDK function's */
  declared: Declared;
  /** The SDK function's name, and the module's functions it calls */
  name: string;
  read: string;
  ask: string | undefined;
  /** Whether the read takes the URL asked after the answer's bytes (an answer's links resolved against it) */
  readsUrl: boolean;
  positional: Param[];
  /** The parameters marked `option`, in its options object at their `default` */
  options: Param[];
  encoding: Encoding;
  /** What it resolves to (`GeocodedPlace[]`, `Route | undefined`) */
  returns: string;
}

export interface Model {
  api: Api;
  featureLayers: FeatureLayer[];
  settings: Setting[];
  moduleFunctions: ModuleFunction[];
  /** The records and the unions the module functions name, the records' fields' too */
  records: Declared[];
  unions: Declared[];
}

const call = (api: Api, owner: Declared, key: string): Call & { name: string } => {
  const name = String(owner.api[key]);
  const found = api.calls[name];

  if (!found) throw new Error(`api: ${owner.name}'s ${key}: no engine call ${name}`);

  return { name, ...found };
};

const featureLayers = (api: Api): FeatureLayer[] =>
  api.items
    .filter((item) => item.kind === 'class' && item.api.method)
    .map((declared) => {
      const method = String(declared.api.method);
      const options = structOf(api, String(declared.api.options));
      const style = structOf(api, String(declared.api.style));
      const flat = style.fields?.find((f) => f.api.flatten);

      return {
        doc: declared.doc,
        deps: declared.deps ?? [],
        options,
        style,
        base: flat ? structOf(api, flat.type) : undefined,
        own: (style.fields ?? []).filter((f) => !f.api.flatten),
        creation: (options.fields ?? []).filter((f) => f.api.option),
        layer: declared.name,
        method,
        kind: lowerFirst(method.replace(/^add/, '')),
        rows: String(declared.api.rows),
        add: call(api, declared, 'engine_add'),
        set: call(api, declared, 'engine_set'),
      };
    })
    .sort((a, b) => a.method.localeCompare(b.method));

const settings = (api: Api): Setting[] =>
  api.items
    .filter((item) => item.kind === 'struct' && item.api.settings)
    .flatMap((item) => item.fields ?? [])
    .map((field) => {
      const name = camel(field.name);
      const engine = text(field.api.engine);
      const store = text(field.api.store);

      if (!engine || !store) throw new Error(`api: the setting ${field.name} needs its engine call and its store`);
      if (!api.calls[engine]) throw new Error(`api: the setting ${field.name}: no engine call ${engine}`);

      return {
        field,
        name,
        setter: `set${upperFirst(name)}`,
        getter: field.api.getter ? `get${upperFirst(name)}` : undefined,
        store,
        engine,
        spread: text(field.api.spread),
        convert: text(field.api.convert),
        default: text(field.api.default),
      };
    });

const ENCODINGS: Encoding[] = ['records', 'record', 'numbers', 'json'];

const moduleFunctions = (api: Api): ModuleFunction[] =>
  api.items
    .filter((item) => item.kind === 'function' && item.api.function && item.api.module === 'services')
    .map((declared) => {
      const name = text(declared.api.name) ?? declared.export ?? camel(declared.name);
      const ask = text(declared.api.ask);
      const asking = ask ? api.items.find((item) => item.kind === 'function' && item.export === ask) : declared;
      const encoding = ENCODINGS.find((e) => e === declared.api.encoding);
      const returns = text(declared.api.returns);

      if (!asking) throw new Error(`api: ${name} asks with ${ask}, not declared (\`api(asks)\`)`);
      if (!encoding || !returns) throw new Error(`api: ${name} needs its encoding and what it returns`);

      const params = asking.params ?? [];

      return {
        declared,
        name,
        read: declared.export ?? camel(declared.name),
        ask,
        readsUrl: ask !== undefined && (declared.params ?? []).length === 2,
        positional: params.filter((p) => !p.api?.option),
        options: params.filter((p) => p.api?.option),
        encoding,
        returns,
      };
    });

/** The declared types a text names (`Route | undefined`, `Vec<WmtsLayer>`), of `kind` */
const named = (api: Api, type: string, kind: Declared['kind']): Declared[] =>
  (type.match(/[A-Z]\w*/g) ?? []).flatMap((name) =>
    api.items.filter((item) => item.kind === kind && item.name === name && (item.api.record || item.api.union)),
  );

/** The records the module functions return, and those their fields name, in the order they are met */
const recordsOf = (api: Api, functions: ModuleFunction[]): Declared[] => {
  const found = new Map<string, Declared>();
  const visit = (record: Declared) => {
    if (found.has(record.name)) return;
    found.set(record.name, record);
    record.fields?.forEach((f) => {
      named(api, f.type, 'struct').forEach(visit);
    });
  };

  functions.forEach((f) => {
    named(api, f.returns, 'struct').forEach(visit);
  });

  return [...found.values()];
};

/** The unions the module functions' parameters and their records' fields name */
const unionsOf = (api: Api, functions: ModuleFunction[], records: Declared[]): Declared[] => {
  const types = [
    ...functions.flatMap((f) => [...f.positional, ...f.options].map((p) => text(p.api?.ts) ?? p.type)),
    ...records.flatMap((r) => (r.fields ?? []).map((f) => f.type)),
  ];
  const unions = types.flatMap((type) => named(api, type, 'enum'));

  return [...new Map(unions.map((u) => [u.name, u])).values()];
};

export const modelOf = (api: Api): Model => {
  const functions = moduleFunctions(api);
  const records = recordsOf(api, functions);

  return {
    api,
    featureLayers: featureLayers(api),
    settings: settings(api),
    moduleFunctions: functions,
    records,
    unions: unionsOf(api, functions, records),
  };
};

/** A target's outputs from isard's model of the API */
export const outputsOf =
  (outputs: (model: Model) => Output[]) =>
  ({ api }: Context): Output[] =>
    outputs(modelOf(api));
