/**
 * The keys an `api(…)` attribute may hold in isard's Rust, by what carries it: their reference (`patterns.ts` says how
 * they go together), and the list `checkKeys` refuses the others by. A key misspelled, on the wrong declaration or of
 * the wrong kind of value stops the build with its name, instead of being read by nothing.
 *
 * Each key says the values it takes: `text` (`default = "2"`, between quotes even for a number: it is written as it
 * is), `flag` (alone: `api(option)`), `yes or no` (`python = false`), `text or flag`, `number`.
 */
import type { Api, Attributes } from 'wasm-facade';

type Kind = 'text' | 'flag' | 'yes or no' | 'text or flag' | 'number';
type Keys = Record<string, readonly [kind: Kind, meaning: string]>;

/** On a struct, an enum, a function, or the empty enum a class is declared by */
const ITEM: Keys = {
  class: ['flag', 'its methods, in the `impl` below it, are declared too'],
  file: ['text', 'the file written, under `packages/typescript/src/generated`'],
  module: ['text', 'the wasm module it is of (`embedded.ts`, `services.ts`), not of the engine'],
  entry: ['text', "the package's entry exporting it (`projections`: `isard/projections`), else the main one"],
  name: ['text', 'its name in TypeScript, when not its own'],
  internal: ['flag', "the SDK's own use: out of its public names"],
  python: ['text', 'how Python adds the layer: `"description"`, by its description'],

  // Types
  interface: ['flag', 'an object the methods take or return, written as an interface'],
  keywords: ['flag', "an object whose fields are Python's keywords too"],
  alias: ['text', 'a type written as this TypeScript'],
  union: ['flag', 'an enum named as a type, not written out where it is used'],
  tag: ['text', "the field telling the variants of an enum apart (`serde`'s)"],
  rename_all: ['text', "how the variants' names are written (`serde`'s)"],
  callback: ['text', "a function the page gives: its type's name"],
  events: ['flag', "an enum of the events `GeoMap.on` takes, each variant's `ts` what its listener is given"],
  host: ['text', 'what the page gives a class: its name, or the members called'],
  js_class: ['text', 'the class of the page it stands for'],
  like: ['text', 'the type of what may stand for the class'],
  like_doc: ['text', "`like`'s documentation"],
  types: [
    'text',
    'the SDK\'s types it names, by module (under `packages/typescript/src`): `"types.ts: A, B; util/color.ts: C"`',
  ],
  generics: ['text', 'its type parameters'],

  // Layers and what the map draws
  method: ['text', "the map's method adding it"],
  options: ['text or flag', "a class's options, by their struct; alone, the struct is the map's own options"],
  style: ['text or flag', "a class's style, by its struct; alone, the struct is a style"],
  defaults: ['text', "the constant holding a style's defaults"],
  deps: ['text', 'what its constructor takes first: `"map: GeoMap"`'],
  base: ['text', 'the hand-written class it extends'],
  converters: ['text', 'the module of the functions its values go through, under `packages/typescript/src`'],
  engine_add: ['text', "the engine's call adding it, its parameters named as the options"],
  engine_set: ['text', "the engine's call replacing its geometry"],
  engine_remove: ['text', "the engine's call removing it"],
  rows: ['text', "the geometry a feature layer's data is read as"],
  feature_layers: ['flag', 'what every feature layer does once added'],
  map_layer: ['flag', 'a layer of the map that is not a feature layer'],
  layer: ['flag', 'a class made by another object than the map (the vector layer)'],
  companions: ['text', "the host of a `layer`'s companions"],
  scene_object: ['flag', 'what the map draws that is not a layer'],
  creation: ['text', 'the function making the values of `engine_add` from the options'],
  values: ['text', "the base's method giving the values of `engine_add` each time"],
  release: ['flag', "the values of `creation` hold what the layer's removal lets go"],
  credits: ['text', 'the option of its credits'],
  component: ['text', 'its React component'],
  description: ['text or flag', "its type in a map's description; alone, the enum of a description's keys"],
  preset: ['text', 'the function giving these options ready-made'],
  placement: ['flag', "a group's options say where its layers go (`before`)"],
  layer_group: ['text', 'the function adding layers together from one piece of data'],
  data: ['text', 'the data of a group: `"graphics: TacticalGraphic[]"`'],
  prepare: ['text', "the function preparing a group's data"],
  group_options: ['flag', "read by nothing: says to a reader that the struct is a group's options"],
  layer_preset: ['flag', "read by nothing: says to a reader that the struct is a group's layer (`preset`)"],

  // The map
  settings: ['flag', "a struct of the map's settings, each field with its setter"],
  map_methods: ['flag', "a class of the map's methods, each one call"],

  // The modules' functions
  function: ['flag', "a function of the module, one of the SDK's"],
  returns: ['text', 'what it returns, in TypeScript'],
  default: ['text', 'its parameters\' values when left out: `"a = 1, b = 2"`'],
  takes: ['text', 'the declared struct its parameters are the fields of, given as one object'],
  record: ['flag', 'an object it takes or returns'],
  input: ['flag', 'a record only taken: its optional fields may be left out'],
  json: ['flag', 'a record or an answer crossing as JSON'],
  flat: ['flag', 'an answer crossing as numbers, and texts beside them'],
  texts: ['text', 'where the texts of a flat answer are'],
  lookup: ['flag', "a table's file the module is given on demand"],
  registers: ['flag', 'a function giving the module what others read'],
  asks: ['flag', "the module's function writing a service's request (another's `ask`)"],
  ask: ['text', "the module's function writing its request (marked `asks`)"],
  follows: ['flag', 'several requests in a row, each step giving the next'],
  pages: ['flag', 'features gathered page by page'],
};

/** On a field of a struct */
const FIELD: Keys = {
  ts: ['text', 'its TypeScript type, when the Rust one does not say it'],
  py: ['text', 'its Python hint, when the Rust type does not say it'],
  name: ['text', 'its name in TypeScript, when not its own'],
  default: ['text', 'its value when left out, a TypeScript literal'],
  py_default: ['text', "its default in Python, when not the TypeScript one's"],
  python: ['yes or no', 'false: not in Python'],
  internal: ['flag', "the SDK's own use"],
  flatten: ['flag', 'the fields of its struct stand in its place'],
  required: ['flag', 'may not be left out'],
  optional: ['flag', 'may be left out'],
  option: ['flag', 'given at the creation, kept by the layer'],
  engine: ['text', "the engine's call setting it"],
  convert: ['text', 'the function its value goes through'],
  store: ['text', 'a setting: where the map keeps it'],
  getter: ['flag', 'a setting: read back too'],
  args: ['text', "a setting: the function making the call's values from the value kept"],
  spread: ['text', 'a setting: the settings its call takes together'],
  attribute: ['text or flag', 'an attribute of `<isard-map>` (`"flag"`: present or not)'],
  param: ['flag', "a preset's field its function takes"],
  value: ['text', "a preset's field: its value"],
  constant: ['text', "a preset's field: exported as this constant too"],
};

/** On a method of a class */
const METHOD: Keys = {
  // What it is
  setting: ['text', "a layer's setting: its name, the value kept"],
  part: ['text', 'sets one field of this setting'],
  entries: ['text', 'changes one entry of this option, a dictionary'],
  keyed: ['text', 'sets a property by key, or the one value of a key, kept by this group'],
  call: ['text', 'a change nothing keeps, by a call of the converters'],
  query: ['text', 'asks this call of the engine'],
  wait: ['text', 'waits until this call of the engine answers (`ready`)'],
  adds: ['flag', 'another method of the map adding the layer, from other `options`'],
  layer: ['text', "a group's layer: its class"],
  function: ['text or flag', "a function of the SDK (`from`) given the map; alone, the module's"],
  // Where its value goes
  engine: ['text', "the engine's call"],
  map: ['text', "the map module's call"],
  send: ['text', 'the method of the hand-written base'],
  convert: ['text', 'the function its value, or its answer, goes through'],
  args: ['text', "the function making the call's values, or the values added as written"],
  from: ['text', "`function`'s module"],
  ready: ['text', 'the function reading what `wait` is answered, undefined for not yet'],
  returns: ['text', 'what it returns, in TypeScript'],
  // How it behaves
  default: ['text', "the setting's value before any change, a TypeScript literal"],
  merge: ['flag', 'takes some of the fields, the others kept'],
  fields: ['text', 'the options its value is the object of'],
  created: ['text', 'the parameters of `engine_add` its value gives'],
  relink: ['flag', 'sent again on a new engine once every layer is there: it names another layer'],
  declared: ['flag', 'only the entries given at the creation'],
  check: ['text', 'the method refusing a value before it is kept'],
  companion: ['text', 'the method told of the value once it is sent'],
  kept: ['text', 'where the map keeps the value, sent again to a new engine'],
  getter: ['flag', 'the kept value is read back too'],
  option: ['text', "the map's option the bindings take again by it"],
  options: ['text', "`adds`: the options' struct"],
  description: ['text', "`adds`: its type in a map's description"],
  method: ['text', "a group's layer: the map's method adding it"],
  preset: ['text', "a group's layer: the struct of its options"],
  component: ['text', 'its React component'],
  changed: ['text', "the component's: the event telling the map changed the value"],
  collected: ['flag', "the component's: the values of all those mounted are given together"],
  generics: ['text', 'its type parameters'],
  ts: ['text', 'its type in TypeScript'],
  python: ['yes or no', 'false: not in Python'],
  internal: ['flag', "the SDK's own use"],
  // A module's class
  many: ['text', 'takes a list, by chunks'],
  out: ['number', 'how many numbers it leaves in the memory shared with the page'],
  unless: ['text', 'the method answering true when there is nothing to convert'],
  application: ['text', "what the application's own object does in its place"],
};

/** On a parameter */
const PARAM: Keys = {
  ts: ['text', 'its TypeScript type, when the Rust one does not say it'],
  py: ['text', 'its Python hint, when the Rust type does not say it'],
  default: ['text', 'its value when left out'],
  optional: ['flag', 'may be left out'],
  option: ['flag', "one of the function's options object"],
  spread: ['flag', 'its elements given one by one'],
  attribute: ['text or flag', 'an attribute of `<isard-map>`'],
  json: ['flag', 'crosses as JSON'],
  read: ['text', 'the function reading it first'],
};

/** On an enum's variant */
const VARIANT: Keys = { ts: ['text', 'its type in TypeScript'] };

const takes = (kind: Kind, value: unknown): boolean => {
  if (kind === 'text') return typeof value === 'string';
  if (kind === 'flag') return value === true;
  if (kind === 'yes or no') return typeof value === 'boolean';
  if (kind === 'number') return typeof value === 'number';

  return typeof value === 'string' || typeof value === 'boolean';
};

const checked = (where: string, keys: Keys, api: Attributes | undefined): void =>
  Object.entries(api ?? {}).forEach(([key, value]) => {
    const [kind] = keys[key] ?? [];

    if (!kind) throw new Error(`api: ${where}: no key \`${key}\` there (scripts/build/api/keys.ts lists them)`);
    if (!takes(kind, value)) throw new Error(`api: ${where}: \`${key}\` takes a ${kind}, not ${JSON.stringify(value)}`);
  });

/** Throws on the first key no target reads where it is, or whose value is not of its kind */
export const checkKeys = (api: Api): void =>
  api.items.forEach((item) => {
    checked(item.name, ITEM, item.api);
    item.fields?.forEach((f) => {
      checked(`${item.name}.${f.name}`, FIELD, f.api);
    });
    item.params?.forEach((p) => {
      checked(`${item.name}(${p.name})`, PARAM, p.api);
    });
    item.variants?.forEach((v) => {
      checked(`${item.name}::${v.name}`, VARIANT, v.api);
    });
    item.methods?.forEach((m) => {
      checked(`${item.name}.${m.name}`, METHOD, m.api);
      m.params?.forEach((p) => {
        checked(`${item.name}.${m.name}(${p.name})`, PARAM, p.api);
      });
    });
  });
