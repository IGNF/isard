/**
 * The patterns of the public API: what the declarations describe, in the terms the targets write them in. A pattern
 * reads the declarations carrying its keys; a target writes each pattern it knows.
 *
 * - feature layer: an options struct with `layer` (lines, circles, fills): its style, its creation's options, the
 *   engine's calls adding and replacing its geometry, the engine calls of its fields
 * - setting: a field of a struct with `settings` (the camera's limits, the background): a setter, a getter where the
 *   map keeps the value as given, the engine's call, the option the bindings take again
 */

import type { Context, Output } from 'wasm-facade';
import {
  type Api,
  type Call,
  camel,
  type Declared,
  type Field,
  lowerFirst,
  structOf,
  text,
  upperFirst,
} from './model.ts';

export interface FeatureLayer {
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

export interface Model {
  api: Api;
  featureLayers: FeatureLayer[];
  settings: Setting[];
}

const call = (api: Api, owner: Declared, key: string): Call & { name: string } => {
  const name = String(owner.api[key]);
  const found = api.calls[name];

  if (!found) throw new Error(`api: ${owner.name}'s ${key}: no engine call ${name}`);

  return { name, ...found };
};

const featureLayers = (api: Api): FeatureLayer[] =>
  api.items
    .filter((item) => item.kind === 'struct' && item.api.layer)
    .map((options) => {
      const method = String(options.api.method);
      const style = structOf(api, String(options.api.style));
      const flat = style.fields?.find((f) => f.api.flatten);

      return {
        options,
        style,
        base: flat ? structOf(api, flat.type) : undefined,
        own: (style.fields ?? []).filter((f) => !f.api.flatten),
        creation: (options.fields ?? []).filter((f) => f.api.option),
        layer: String(options.api.layer),
        method,
        kind: lowerFirst(method.replace(/^add/, '')),
        rows: String(options.api.rows),
        add: call(api, options, 'engine_add'),
        set: call(api, options, 'engine_set'),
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

export const modelOf = (api: Api): Model => ({ api, featureLayers: featureLayers(api), settings: settings(api) });

/** A target's outputs from isard's model of the API */
export const outputsOf =
  (outputs: (model: Model) => Output[]) =>
  ({ api }: Context): Output[] =>
    outputs(modelOf(api));
