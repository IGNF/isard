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

import { type Context, type Flat, flatOf, moduleApi, type Output, optionParams } from 'wasm-facade';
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

/** A service of the SDK: the module's function writing its requests and the one reading each answer, declared with
 * `module = "services"`. Its answer crosses flat (wasm-facade's `flat`: numbers, and texts, rebuilt into its records),
 * as JSON (a record that nests), or as numbers (a `Float64Array`, the answers' joined) */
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
  flat: Flat | undefined;
  /** What it resolves to (`GeocodedPlace[]`, `Route | undefined`, `Float64Array`) */
  returns: string;
}

export interface Model {
  api: Api;
  featureLayers: FeatureLayer[];
  settings: Setting[];
  /** The services, and the declarations of their module (`module = "services"`) */
  moduleFunctions: ModuleFunction[];
  services: Api;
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

const moduleFunctions = (services: Api): ModuleFunction[] =>
  services.items
    .filter((item) => item.kind === 'function' && item.api.function)
    .map((declared) => {
      const name = text(declared.api.name) ?? declared.export ?? camel(declared.name);
      const ask = text(declared.api.ask);
      const asking = ask ? services.items.find((item) => item.kind === 'function' && item.export === ask) : declared;
      const returns = text(declared.api.returns);

      if (!asking) throw new Error(`api: ${name} asks with ${ask}, not declared (\`api(asks, module = "services")\`)`);
      if (!returns) throw new Error(`api: ${name} needs what it returns`);

      return {
        declared,
        name,
        read: declared.export ?? camel(declared.name),
        ask,
        readsUrl: ask !== undefined && (declared.params ?? []).length === 2,
        ...optionParams(asking.params ?? []),
        flat: flatOf(services, declared),
        returns,
      };
    });

export const modelOf = (api: Api): Model => {
  const services = moduleApi(api, 'services');

  return {
    api,
    featureLayers: featureLayers(api),
    settings: settings(api),
    moduleFunctions: moduleFunctions(services),
    services,
  };
};

/** A target's outputs from isard's model of the API */
export const outputsOf =
  (outputs: (model: Model) => Output[]) =>
  ({ api }: Context): Output[] =>
    outputs(modelOf(api));
