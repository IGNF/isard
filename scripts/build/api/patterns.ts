/**
 * The patterns of the public API: what the declarations describe, in the terms the targets write them in. A pattern
 * reads the declarations carrying its keys; a target writes each pattern it knows.
 *
 * - feature layer: a class with `method` (lines, circles, fills): what its constructor takes first (`deps`), its
 *   options and style, its creation's options, the engine's calls adding and replacing its geometry, the engine calls
 *   of its fields
 * - feature layers' methods: a class with `feature_layers`, what every feature layer does once added, over its
 *   hand-written base (`base`): its settings (as a map layer's, sent by the base's method `send`), its methods setting
 *   one field of a setting (`part = "<setting>"`: `setFilter`), and its other methods, each one call of the base's
 *   method `send` with its values, returning what it returns (`returns`: `featureAt`, `toGeoJson`)
 * - layer: a class with `layer` (the vector layer), made by another object than the map and reading no data: what its
 *   constructor takes first (`deps`), its options, its settings (a method `setting = "<name>"`: the value kept, its
 *   getter, the engine call `engine` or the function `convert` sending it), its properties by key (a method
 *   `keyed = "<group>"` taking `(key, name, value)`, or `(key, value)` for the one value of a key (`setFilter`): each
 *   key's values kept by group, its getter, the engine call sending the value as JSON text), the method of its companions each change calls (`companion`), and its companions:
 *   the host `companions` names, written by hand in TypeScript
 * - map layer: a class with `map_layer` (the models), a layer the map adds (`method`) that is not a feature layer.
 *   On the class:
 *   - `file`: its file
 *   - `deps`: what its constructor takes first
 *   - `engine_add`: the engine call adding it, from its options marked `option` (one with `convert = "<converter>"`
 *     passed as that converter makes it: a point cloud's CRS as the page's function)
 *   - `creation`: the converter making `engine_add`'s values of its options once, instead (a model's `blob:` URL)
 *   - `release`: what `creation` made is let go by its `release` once the layer is removed
 *   - `converters`: the module of its converters
 *   - `base`: a hand-written class of that module it extends (the raster layer's)
 *   - `values`: the base's method making the values of its creation each time it is created
 *   - `credits`: its option of credits
 *   - `types`: the types its options name from the SDK's modules
 *   - `python = "description"`: Python adds it by its description, as `map.add` would, its id returned; else by the
 *     map's method, its handle returned
 *
 *   On a field of its options:
 *   - `flatten`: a struct's fields are options too, each optional, which its presets name too (a point cloud's style)
 *   - `internal`: a value of its creation the SDK alone gives (the placement `addSplats` makes): its constructor takes
 *     it, its public options do not have it
 *
 *   On a method:
 *   - `setting = "<name>"`: a setting, as a layer's (the value kept, its getter, sent by `engine` or `convert`)
 *   - `relink` (a setting): sent again once the layers of a new engine are all there
 *   - `merge` (a setting): the setter takes some of its fields, the others kept; without a `default`, each field is the
 *     option of its name, or the field's own `default`
 *   - `companion` (a setting): a method of the layer's base called with the new value
 *   - `check` (a setting): a method of the base called with the value first, throwing on a value refused
 *   - `send` (a setting): the base's method sending it, with what the layer knows besides
 *   - `args` (a setting): the function making the engine call's values of the one kept
 *   - `created` (a setting): the parameters of `engine_add` it gives, so that its creation sends it no second time
 *   - `fields` (a setting): the options its value is the object of, `vertices` and `instances`
 *   - `default` (a parameter after a setting's value): a value more, kept beside it: `setAnchor(anchor, altitude)`
 *   - `entries = "<option>"`: a method taking a name and a value changes the option's dictionary, each entry kept by
 *     its name, sent by `convert`
 *   - `declared` (entries): only the names the option gave
 *   - `call = "<converter>"`: a change nothing keeps (a texture's region)
 *   - `query = "<engine call>"`: a query, its answer read by the function `convert`, or returned as it is
 *   - `wait = "<engine call>"`: an asynchronous method, the engine asked again until the converter `ready` reads its
 *     answer as a value, past a timeout rejected; with `setting`, once the value is sent (a 3D Tiles layer's box
 *     refined)
 *   - `adds`: another method of the map adding it from other options, its `options` made the class's by the
 *     converter `convert` (`addSplats`)
 * - scene object: a class with `scene_object` (the effects), what the map draws that is not a layer: its engine calls
 *   (`engine_add` with its options in the call's order, at their `default` when left out; `engine_remove`), its settings
 *   (read as properties: `effect.enabled`), given again to a new engine, and its React component (`component`): made
 *   anew when an option of its creation changes, its settings set as they change
 * - layer group: a class with `layer_group = "<function>"` (a plan's tactical graphics, the military symbols): several
 *   feature layers added together by a function of an entry point, from one piece of data (`data = "<name>: <type>"`,
 *   a value the function takes after the map; else its options' `data`) and the group's options (a struct with
 *   `group_options`, a field with a `default` optional). Each method `layer = "<its class>"` is a layer of the group,
 *   added by the map's `method` with the ready-made options of its `preset` (a struct with `layer_preset`: each field a
 *   TypeScript expression, `value`, of the data, the options and what was prepared). `prepare` names the function of
 *   `converters` making, from the map and the options, what prepares each data before the layers read it (`of(data)`,
 *   kept as `prepared`: the military symbols' images) and lets it go with the group (`release()`); `host` the map's
 *   members it calls. The group has `setData`, each layer's data replaced, and `remove`
 * - setting: a field of a struct with `settings` (the camera's limits, the background): a setter, a getter where the
 *   map keeps the value as given, the engine's call, the option the bindings take again
 * - map method: a method of a class with `map_methods` (the camera's, the time's, the relief's): one engine call
 *   (`engine`; a kept value's made by the function `args` of the module `from`: a swipe's layers as their ids), one
 *   call of the map module's object (`map`, `MapModel`: what outlives the engine), one call of an SDK's
 *   function given the map first (`function`, its module `from`, its last values `args`: an archive added), or one call
 *   of the map's internal method (`send`, where the page's side takes part), with the values as they are (a value
 *   `spread` given element by element), what it returns (`returns`), each value's TypeScript type (`ts`) and Rust
 *   type, the map's option the bindings take again through it (`option`); an engine call whose one value the map
 *   keeps (`kept = "<field>"`: given again to a new engine, read by its getter with `getter`), the map's own method
 *   told the value once the engine has it (`companion`: the page's side, a clipping volume's handles). Its component
 *   (`component`) sets its value while mounted, or with `collected` gives the map the values of all those mounted
 *   together (`<Viewshed>`)
 * - interface: a struct with `keywords` (Python's keywords too) or `interface`, an object the map's methods take or
 *   return: its TypeScript interface, a flattened struct extended, an `Option` field optional unless `required`; a
 *   variant of a union of objects told apart by a field (`api(union, tag = "shape")`, serde's `tag`) has that field,
 *   its value the variant's name (`shape: 'box'`)
 * - the types an option or a value takes besides (model.ts's `tsType`): a function the page gives (a free `fn` with
 *   `callback = "<its type>"`, `async` for a promise: a point cloud's files over a box, a CRS's inverse called on a
 *   batch, its lists of numbers typed arrays), a union of values (an enum with `union` whose variants carry one value
 *   each: `Enabled(bool)`, `Tuned(EdlStyle)`), a dictionary (`BTreeMap<u8, ClassStyle>`: `Record<number, ClassStyle>`)
 * - service: a `function` of the services module (`module = "services"`) reading an answer, the SDK's function `name`:
 *   the module's function writing its requests (`ask`) and its parameters (those marked `option` in its options at
 *   their `default`), how the answer crosses (`flat`, `json`), the record it returns, whether it takes several requests in
 *   a row (`follows`), or of features page by page (`pages`); and the records and unions those name
 */

import { type Context, type Flat, flatOf, type Host, hosts, moduleApi, type Output, optionParams } from 'wasm-facade';
import { checkKeys } from './keys.ts';
import {
  type Api,
  type Call,
  camel,
  type Declared,
  type Field,
  fieldType,
  isNumber,
  kebab,
  lowerFirst,
  type Param,
  type Signature,
  structOf,
  text,
  tsType,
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
  /** Its own module (`file`, the volumes': `generated/city/volumes.ts`) over its hand-written base there (`base`, in
   * its converters' module `converters`), which reads its data and sends it; otherwise written in
   * `generated/data/features.ts` over the generated `FeatureLayer` */
  file: string | undefined;
  classBase: string | undefined;
  converters: string | undefined;
  /** Its methods, each one call of its base's method (`send`) */
  calls: FeatureLayerCall[];
  /** Its own settings and the methods setting one of their fields, a layer over its own base that is not a
   * `FeatureLayer` (the symbols: `setStyle`, `getStyle`, `setFilter`); none for the others, which have the
   * `feature_layers`' */
  settings: LayerSetting[];
  parts: FeatureLayerPart[];
  /** The types its own file names from the SDK's modules (`types`) */
  types: { module: string; names: string[] }[];
}

/** A method of every feature layer setting one field of a setting alone (`part`: `setFilter` is `setStyle({ filter })`) */
export interface FeatureLayerPart {
  doc: string;
  name: string;
  param: string;
  type: string;
  /** The setting's setter it calls */
  setter: string;
}

/** A method of every feature layer that is one call of its base's method (`send`), its values passed on */
export interface FeatureLayerCall {
  doc: string;
  name: string;
  /** Its parameters; `optional` one the caller may leave out (`Option<…>` in Rust: a tile's `key`) */
  params: { name: string; type: string; optional: boolean }[];
  send: string;
  returns: string;
}

/** What every feature layer does once added (`feature_layers`): its abstract class over the hand-written base */
export interface FeatureLayerMethods {
  name: string;
  doc: string;
  base: string;
  settings: LayerSetting[];
  parts: FeatureLayerPart[];
  calls: FeatureLayerCall[];
}

/** A setting of a layer: a value kept, its setter and getter, how it reaches the engine */
export interface LayerSetting {
  doc: string;
  /** Its name in TypeScript (`facades`), its setter's and getter's (`setFacades`, `getFacades`) */
  name: string;
  setter: string;
  getter: string;
  param: string;
  type: string;
  /** Its value before any change, a TypeScript literal (`default`), else the option of that name as given */
  default: string | undefined;
  /** The engine call taking `(id, value)`, the function taking `(engine, id, value)` (`convert`), or the method of the
   * layer's base taking them (`send`: a value sent with what the layer knows besides, the map's quality) */
  engine: string | undefined;
  convert: string | undefined;
  send: string | undefined;
  /** What its setter waits for once the value is sent (`wait`): its setter is then asynchronous, and has no getter */
  wait: LayerWait | undefined;
  /** The companions' method told of the new value */
  companion: string | undefined;
  /** The companions' method that checks the new value before anything is kept or sent (`check`): it throws on a value
   * refused, the layer left as it was */
  check: string | undefined;
  /** Merged into the value kept (`merge`): the setter takes some of its fields, the others kept */
  merge: boolean;
  /** The function making the engine call's values of the value kept (`args`: a box in Mercator) */
  args: string | undefined;
  /** The parameters of the layer's `engine_add` its value gives (`created`), as Rust names them */
  created: string[];
  /** The options its value is the object of (`fields = "vertices, instances"`) */
  fields: string[];
  /** The values its setter takes after the first, each kept beside it: name, type, value when left out */
  more: { name: string; type: string; default: string }[];
}

/** An option's dictionary changed entry by entry (`entries = "uniforms"`: `setUniform(name, value)`) */
export interface LayerEntries {
  doc: string;
  /** The option and the field keeping it, the type of its values */
  name: string;
  value: string;
  /** Its setter and getter (`setUniform`, `getUniform`), what the setter takes after the entry's name */
  setter: string;
  getter: string;
  param: { name: string; type: string };
  /** The function sending an entry: `(engine, id, name, value)` */
  convert: string;
  /** Only the names given at the creation (`declared`): another throws */
  declared: boolean;
}

/** A change of the engine's layer nothing keeps (`call = "updateGroundTexture"`), by a function of the converters */
export interface LayerCall {
  doc: string;
  name: string;
  params: { name: string; type: string }[];
  call: string;
}

/** Properties of a layer set by key (MapLibre's `setPaintProperty(layer, name, value)`), kept by group */
export interface LayerKeyed {
  doc: string;
  /** The group (`paint`), its setter's and getter's names (`setPaintProperty`, `getPaintProperty`) */
  group: string;
  /** Whether a key has properties by name (`setPaintProperty(layer, name, value)`), or one value
   * (`setFilter(layer, filter)`) */
  named: boolean;
  setter: string;
  getter: string;
  /** The engine call taking `(id, key, name, value as JSON text)`, without `name` when not `named` */
  engine: string;
  /** The companions' method told of a change */
  companion: string | undefined;
}

/** A question to the engine about a layer (`query`): its answer as it is, or read by a converter */
export interface LayerQuery {
  doc: string;
  name: string;
  params: { name: string; type: string }[];
  engine: string;
  convert: string | undefined;
  returns: string;
}

/** A state of the engine a layer's method waits for (`wait = "<engine call>"`): the engine asked again until the
 * converter `ready` reads its answer as a value (undefined: not yet), the method resolved with that value */
export interface LayerWait {
  doc: string;
  name: string;
  /** What the method takes, sent to the engine at each asking after the layer's id (a box whose coverage is waited
   * for); none for a setting's wait */
  params: { name: string; type: string }[];
  /** The method as an error past its timeout names it (`Tiles3dLayer.bounds()`) */
  called: string;
  engine: string;
  ready: string;
  returns: string;
}

/** Another method of the map adding the same class from other options (`adds`: `addSplats`, a 3D Tiles layer of one
 * file): the converter `convert` makes the class's options from them */
export interface MapLayerAdd {
  doc: string;
  method: string;
  options: Declared;
  convert: string;
  /** Its type in a map's description (`description`): such a layer is made anew whatever changed */
  description: string | undefined;
}

/** A map layer as a map's description gives it (`description = "<type>"`: `{ type: 'raster', …its options }`): its type,
 * the keys `setStyle` takes (the fields of its merged setting's struct), and its options a setting of its own sets
 * (`mask`: `setMask`; `values` too, which a binding's description adds), each with the value its setter is given for
 * undefined (its setting's default, when a literal) */
export interface MapLayerDescription {
  type: string;
  styleKeys: string[];
  own: OwnKey[];
}

/** An option a setter of the layer's own sets: with its value (`default` for undefined), with others (`given`: what the
 * setter takes, from the description), or entry by entry (`each`) */
export interface OwnKey {
  key: string;
  setter: string;
  default?: string | undefined;
  given?: string[] | undefined;
  each?: boolean;
}

/** A ready-made set of a map layer's options (a struct with `preset = "<function>"`, `options = "<its options>"`: the
 * IGN's Bâtiments 3D): the function giving them, what it takes first, the options it is given over them. A field
 * `param` is a value the function takes (a virtual point cloud's URL), kept as the option of its name if there is one;
 * another field's `value` is a TypeScript literal, or an expression of those values; one with `constant = "<NAME>"` is
 * exported as that constant too, its doc the field's; one with `convert = "<function>"` is what that function of the
 * layer's converters makes of the values (a VPC's files over a box) */
export interface MapLayerPreset {
  doc: string;
  name: string;
  params: { name: string; type: string }[];
  values: { name: string; value: string; constant: { name: string; doc: string } | undefined }[];
  /** The layer's converters its values call */
  converters: string[];
}

/** A value of a map layer's creation: an option or a field of what `creation` makes, passed as `convert` makes it; or
 * the values a setting gives (`created`) */
export type LayerCreation =
  { name: string; convert: string | undefined; setting?: undefined } | { setting: LayerSetting };

/** A layer the map adds that is not a feature layer (the models): its class written whole from its declaration */
export interface MapLayer {
  name: string;
  doc: string;
  /** Its file under `generated/`, and its converters' module, under the SDK's sources */
  file: string;
  converters: string;
  deps: Dependency[];
  options: Declared;
  /** The map's method adding it, the engine call doing so from the values of its creation, in its order */
  method: string;
  add: Call & { name: string };
  /** The values of its creation (camel case): its options marked `option`, or the fields of what `creation` makes;
   * each passed as the converter `convert` makes it, if it has one */
  creation: LayerCreation[];
  /** The converter making the values of its creation once from its options, if any, and whether they hold what is let
   * go once the layer is removed (`release`) */
  prepare: string | undefined;
  releases: boolean;
  /** The hand-written class it extends rather than the map's `Layer` (`base`, in its converters' module), and that
   * class's method giving the values of its creation each time it is created (`values`: a time, a source changing) */
  base: string | undefined;
  values: string | undefined;
  /** Its option of credits (`credits`), shown by the attribution control while it is on the map */
  credits: string | undefined;
  /** The TypeScript types its options name that are not declared in Rust, by module under the SDK's sources (`types =
   * "types.ts: A, B; util/color.ts: C"`) */
  types: { module: string; names: string[] }[];
  settings: (LayerSetting & { relink: boolean })[];
  entries: LayerEntries[];
  calls: LayerCall[];
  queries: LayerQuery[];
  /** Its methods waiting for a state of the engine, besides its settings' (`wait` without `setting`) */
  waits: LayerWait[];
  /** The map's other methods adding it (`adds`) */
  adds: MapLayerAdd[];
  /** Its options ready-made (`preset`) */
  presets: MapLayerPreset[];
  /** How a map's description gives it, if one does */
  description: MapLayerDescription | undefined;
  /** Its React component (`component = "StreetWind"`): `<Layer>` of its description's type */
  component: string | undefined;
  /** How Python adds it: by its description, its id returned (`python = "description"`: `m.add_tiles3d(url)`), or
   * else by the map's method, its handle returned */
  pythonDescribed: boolean;
}

/** What the map draws that is not a layer (`scene_object`: an effect): its class, given again to a new engine */
export interface SceneObject {
  name: string;
  doc: string;
  file: string;
  converters: string;
  options: Declared;
  /** The map's method adding it, the engine calls doing so and removing it */
  method: string;
  add: string;
  remove: string;
  /** The options of its creation in the engine call's order, each with its value when left out */
  creation: { name: string; default: string | undefined }[];
  settings: LayerSetting[];
  component: string | undefined;
}

/** A layer of a group: the map's method adding it and the options it is added with */
export interface GroupLayer {
  doc: string;
  /** Its name in the group, its class (`FillLayer<TacticalProperties>`) and the map's method adding it */
  name: string;
  type: string;
  method: string;
  /** Its options (camel case), each a TypeScript expression; `data` its part of the group's data */
  values: { name: string; value: string }[];
}

/** Feature layers added together from one piece of data (`layer_group`): the function adding them, what it returns */
export interface LayerGroup {
  name: string;
  doc: string;
  /** The function adding it, its file under `generated/`, its type parameters (`generics`) */
  function: string;
  file: string;
  generics: string | undefined;
  /** The data the layers read: its name and type; `positional` when the function takes it after the map, else it is
   * its options' `data` */
  data: { name: string; type: string; positional: boolean };
  options: Declared;
  /** Whether its options say where its layers go among the map's (`placement`: `before`) */
  placement: boolean;
  /** The function of `converters` preparing each data (`prepare`), and the map's members it calls (`host`) */
  prepare: string | undefined;
  converters: string | undefined;
  host: string[];
  layers: GroupLayer[];
  /** The types its file names from the SDK's modules (`types`) */
  types: { module: string; names: string[] }[];
}

export interface LayerClass {
  name: string;
  doc: string;
  deps: Dependency[];
  options: Declared;
  settings: LayerSetting[];
  keyed: LayerKeyed[];
  /** Its companions, written by hand (the host `companions` names) */
  companions: Host;
}

/** A method of the map that is one call with the same values (`api(class, map_methods)`: its camera, its time): of
 * the engine (`engine`), of the map module's object (`map`), whose changes return what they changed, or of the map's
 * own internal method (`send`) when the page's side takes part (the relief's COGs, read by the page's workers) */
export interface MapMethod {
  doc: string;
  name: string;
  /** Its values: name, TypeScript type, Python hint if it says one, whether optional, the Rust type declared (a `keywords` struct for Python), and
   * whether the call takes its elements one by one (`spread`: a `[lon, lat]` given as two numbers) */
  params: {
    name: string;
    type: string;
    py: string | undefined;
    optional: boolean;
    rust: string;
    spread: boolean;
    /** Its value when left out (`default = "0"`), as written in TypeScript and Python */
    default: string | undefined;
  }[];
  /** What it returns, in TypeScript; undefined: nothing */
  returns: string | undefined;
  /** The object called and its method: the engine, the map module's object, a function of the SDK (`function`, its
   * module `from`) given the map first, then its values, then `args` as written (an archive's scheme), or the map itself. For
   * an engine call whose value is kept, `args` is the function of `from` making the call's values */
  on: 'engine' | 'model' | 'function' | 'map';
  call: string;
  from: string | undefined;
  args: string | undefined;
  /** The map's option the bindings take again through it (`time`), if any */
  option: string | undefined;
  /** The function of `map/readings.ts` making its result from the call's (`convert = "surfaceHit"`: the engine's
   * numbers made an object); undefined: the call's result as it is */
  convert: string | undefined;
  /** Whether Python has it (`python = false`: a method taking a layer object, the page's) */
  python: boolean;
  /** Its type parameters (`generics = "P = Properties"`: a layer of any features' properties), if any */
  generics: string | undefined;
  /** Where the map keeps the value it was last called with (`kept = "clipVolume"`), sent again to a new engine
   * (`sendKept`); undefined: not kept */
  kept: string | undefined;
  /** Whether the kept value has its getter (`getter`: `getClipVolume`) */
  getter: boolean;
  /** The map's own method told the value once the engine has it (`companion`: the page's side, the handles of a
   * clipping volume); undefined: none */
  companion: string | undefined;
  /** Its React component (`component = "ClipVolume"`): the value set while it is mounted, its props the value's
   * fields; the type of that value, the map's event telling the value changed by the map itself (`changed`), and
   * whether the values of all those mounted are given together (`collected`) */
  component: { name: string; value: string; changed: string | undefined; collected: boolean } | undefined;
}

/** An attribute of `<isard-map>` (`attribute` on a field of the map's options or on a map method's value): its name,
 * the option it gives, how its text is read (`attribute = "flag"`: present, `true` or `false`, else a name), and whether
 * it moves the camera (a field of `Camera`) rather than an option taken again */
export interface ElementAttribute {
  name: string;
  option: string;
  read: 'number' | 'position' | 'flag' | 'text';
  camera: boolean;
}

/** A struct the methods take or return as an object (`keywords`: Python's keywords too; `interface`), its
 * TypeScript interface written in `generated/types.ts` */
export type Interface = Declared & { kind: 'struct' };

export interface Setting {
  field: Field;
  /** Its name in TypeScript (`maxPitch`), its setter's and getter's (`setMaxPitch`, `getMaxPitch`) */
  name: string;
  setter: string;
  getter: string | undefined;
  /** Where the map keeps it (`settings.<store>`), the engine's call and the settings it takes (`spread`), or the
   * function making the call's values from the value kept (`args`: a projection's code from its name) */
  store: string;
  engine: string;
  spread: string | undefined;
  args: string | undefined;
  /** Its TypeScript type when the Rust one does not say it (`ts`) */
  ts: string | undefined;
  /** Whether `<isard-map>` has an attribute for it (`attribute = false`: an object, a boolean) */
  attribute: boolean;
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
  /** Whether it takes several requests in a row (`follows`): its ask and each read give a step as JSON, the next
   * request and the state its read takes again (`{ ask, carry }`), or the result (`{ done }`) */
  follows: boolean;
  /** Whether it gathers GeoJSON features page by page (`pages`): its ask and each read give the next pages, asked
   * together, and the state their reads take again (`{ ask: [...], carry }`), or how the pages' features are gathered
   * (`{ done: { count, crs } }`, `featureCollection`) */
  pages: boolean;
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
  featureLayerMethods: FeatureLayerMethods | undefined;
  layers: LayerClass[];
  layerGroups: LayerGroup[];
  mapLayers: MapLayer[];
  sceneObjects: SceneObject[];
  settings: Setting[];
  mapMethods: MapMethod[];
  /** `<isard-map>`'s attributes but the settings' (each setting is one) */
  attributes: ElementAttribute[];
  interfaces: Interface[];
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
    .filter((item) => item.kind === 'class' && item.api.method && !item.api.map_layer && !item.api.scene_object)
    .map((declared) => {
      const method = String(declared.api.method);
      const options = structOf(api, String(declared.api.options));
      const style = structOf(api, String(declared.api.style));
      const flat = style.fields?.find((f) => f.api.flatten);
      const classBase = text(declared.api.base);

      if (classBase && (!declared.api.file || !declared.api.converters))
        throw new Error(`api: ${declared.name} over its base needs its own file and its base's module`);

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
        // A layer over its own base reads and sends its data there: no engine calls of its own
        add: classBase ? { name: '', doc: '', params: [] } : call(api, declared, 'engine_add'),
        set: classBase ? { name: '', doc: '', params: [] } : call(api, declared, 'engine_set'),
        file: text(declared.api.file),
        classBase,
        converters: text(declared.api.converters),
        calls: (declared.methods ?? [])
          .filter((m) => !m.api.setting && !m.api.part)
          .map((m) => baseCall(api, declared.name, m)),
        settings: settingsOf(api, declared),
        parts: partsOf(api, declared),
        types: typesOf(declared),
      };
    })
    .sort((a, b) => a.method.localeCompare(b.method));

/** The TypeScript types a class names from the SDK's modules (`types = "types.ts: A, B; util/color.ts: C"`) */
const typesOf = (declared: Declared): { module: string; names: string[] }[] =>
  (text(declared.api.types) ?? '')
    .split(';')
    .filter((group) => group.trim())
    .map((group) => {
      const [module = '', names = ''] = group.split(':');

      return { module: module.trim(), names: names.split(',').map((n) => n.trim()) };
    });

/** The parameters of a declared method, as TypeScript names and types; `optional` when its Rust type is an `Option` */
const paramsOf = (api: Api, method: Signature) =>
  (method.params ?? []).map((p) => ({
    name: camel(p.name),
    type: text(p.api?.ts) ?? tsType(api, p.type),
    optional: p.type.startsWith('Option<'),
  }));

/** A method that is one call of the layer's base's method (`send`), its values passed on */
const baseCall = (api: Api, layer: string, m: Signature): FeatureLayerCall => {
  const send = text(m.api.send);

  if (!send) throw new Error(`api: ${layer}.${m.name} needs the base's method doing it (\`send\`)`);

  return { doc: m.doc, name: camel(m.name), params: paramsOf(api, m), send, returns: text(m.api.returns) ?? 'void' };
};

const featureLayerMethods = (api: Api): FeatureLayerMethods | undefined => {
  const declared = api.items.find((item) => item.kind === 'class' && item.api.feature_layers);

  if (!declared) return undefined;

  const base = text(declared.api.base);
  const methods = declared.methods ?? [];

  if (!base) throw new Error(`api: ${declared.name} (feature_layers) needs its hand-written base`);

  return {
    name: declared.name,
    doc: declared.doc,
    base,
    settings: settingsOf(api, declared),
    parts: partsOf(api, declared),
    calls: methods.filter((m) => !m.api.setting && !m.api.part).map((m) => baseCall(api, declared.name, m)),
  };
};

/** A class's settings (`setting`): each a value kept, its setter and getter */
const settingsOf = (api: Api, declared: Declared): LayerSetting[] =>
  (declared.methods ?? []).filter((m) => m.api.setting).map((m) => layerSetting(api, declared.name, m));

/** A class's methods setting one field of one of its settings alone (`part`: `setFilter` is `setStyle({ filter })`) */
const partsOf = (api: Api, declared: Declared): FeatureLayerPart[] => {
  const settings = settingsOf(api, declared);

  return (declared.methods ?? [])
    .filter((m) => m.api.part)
    .map((m) => {
      const setting = settings.find((s) => s.name === m.api.part);
      const [param] = paramsOf(api, m);

      if (!setting || !param || m.params?.length !== 1)
        throw new Error(`api: ${declared.name}.${m.name} (part) takes one field of a setting declared before`);

      return { doc: m.doc, name: camel(m.name), param: param.name, type: param.type, setter: setting.setter };
    });
};

const layerSetting = (api: Api, layer: string, method: Signature): LayerSetting => {
  const name = String(method.api.setting);
  const [param, ...more] = method.params ?? [];
  const fields = namesIn(method.api.fields);

  if (!param) throw new Error(`api: ${layer}.${method.name} (setting) takes a value`);

  return {
    // `internal`: the SDK's own setting, its setter and getter out of its declarations
    doc: method.api.internal === true && !method.doc.startsWith('@internal') ? `@internal ${method.doc}` : method.doc,
    name,
    setter: camel(method.name),
    getter: `get${upperFirst(name)}`,
    param: camel(param.name),
    type: text(param.api?.ts) ?? tsType(api, param.type),
    default: fields.length
      ? `{ ${fields.map((f) => `${camel(f)}: options.${camel(f)}`).join(', ')} }`
      : (text(method.api.default) ?? (method.api.merge === true ? optionsOfStyle(api, param) : undefined)),
    engine: text(method.api.engine),
    convert: text(method.api.convert),
    send: text(method.api.send),
    wait: method.api.wait ? layerWait(layer, method) : undefined,
    companion: text(method.api.companion),
    check: text(method.api.check),
    merge: method.api.merge === true,
    args: text(method.api.args),
    created: namesIn(method.api.created),
    fields: fields.map(camel),
    more: more.map((p) => {
      const value = text(p.api?.default);

      if (!value)
        throw new Error(`api: ${layer}.${method.name} (setting): ${p.name}, after its value, needs its \`default\``);

      return { name: camel(p.name), type: text(p.api?.ts) ?? tsType(api, p.type), default: value };
    }),
  };
};

/** An option's dictionary changed entry by entry: its values' type read from the option's */
const layerEntries = (api: Api, layer: string, options: Declared, method: Signature): LayerEntries => {
  const name = String(method.api.entries);
  const convert = text(method.api.convert);
  const option = options.fields?.find((f) => camel(f.name) === name);
  const value = option && /^Record<string, (.*)>$/.exec(fieldType(api, option).replace(/ \| undefined$/, ''))?.[1];
  const [, param] = paramsOf(api, method);

  if (!value) throw new Error(`api: ${layer}.${method.name}: ${name} is not a dictionary of its options`);
  if (!param || method.params?.length !== 2 || !convert)
    throw new Error(`api: ${layer}.${method.name} (entries) takes a name and a value, sent by \`convert\``);

  return {
    doc: method.doc,
    name,
    value,
    setter: camel(method.name),
    getter: camel(method.name.replace(/^set_/, 'get_')),
    param,
    convert,
    declared: method.api.declared === true,
  };
};

/** The class's methods, each of one of the `patterns`; one of none would be written nowhere */
const methodsOf = (declared: Declared, patterns: string[]): Signature[] => {
  const methods = declared.methods ?? [];
  const lost = methods.find((m) => !patterns.some((key) => m.api[key]));

  if (lost) throw new Error(`api: ${declared.name}.${lost.name} matches no pattern: one of ${patterns.join(', ')}`);

  return methods;
};

/** The options of a map layer that nothing reads: given by the application, they would do nothing */
const unreadOptions = (
  api: Api,
  options: Declared,
  layer: Pick<MapLayer, 'settings' | 'entries' | 'credits'>,
): string[] =>
  optionFields(api, options)
    .filter((f) => !f.api.option)
    .map((f) => camel(f.name))
    .filter((name) => {
      const read = new RegExp(`\\boptions\\.${name}\\b`);

      return !(
        name === layer.credits ||
        layer.entries.some((e) => e.name === name) ||
        layer.settings.some((s) => s.name === name || s.more.some((m) => m.name === name) || read.test(s.default ?? ''))
      );
    });

/** The names a declaration lists in a text (`created = "lon, lat"`) */
const namesIn = (list: Signature['api'][string]): string[] =>
  (text(list) ?? '').split(',').flatMap((name) => name.trim() || []);

const layerWait = (layer: string, method: Signature, params: LayerWait['params'] = []): LayerWait => {
  const ready = text(method.api.ready);

  if (!ready) throw new Error(`api: ${layer}.${method.name} (wait) needs its converter \`ready\``);

  return {
    doc: method.doc,
    name: camel(method.name),
    params,
    called: `${layer}.${camel(method.name)}()`,
    engine: String(method.api.wait),
    ready,
    returns: text(method.api.returns) ?? 'void',
  };
};

const layerKeyed = (layer: string, method: Signature): LayerKeyed => {
  const group = String(method.api.keyed);
  const engine = text(method.api.engine);

  const count = method.params?.length;

  if (count !== 2 && count !== 3)
    throw new Error(`api: ${layer}.${method.name} (keyed) takes (key, name, value) or (key, value)`);
  if (!engine) throw new Error(`api: ${layer}.${method.name} (keyed) needs its engine call`);

  return {
    doc: method.doc,
    group,
    named: count === 3,
    setter: camel(method.name),
    getter: camel(method.name.replace(/^set_/, 'get_')),
    engine,
    companion: text(method.api.companion),
  };
};

const layers = (api: Api): LayerClass[] =>
  api.items
    .filter((item) => item.kind === 'class' && item.api.layer)
    .map((declared) => {
      const companions = hosts(api).find((h) => h.name === text(declared.api.companions));

      if (!companions) throw new Error(`api: ${declared.name}'s companions: no host ${declared.api.companions}`);

      return {
        name: declared.name,
        doc: declared.doc,
        deps: declared.deps ?? [],
        options: structOf(api, String(declared.api.options)),
        settings: settingsOf(api, declared),
        keyed: methodsOf(declared, ['setting', 'keyed'])
          .filter((m) => m.api.keyed)
          .map((m) => layerKeyed(declared.name, m)),
        companions,
      };
    });

const groupLayer = (api: Api, group: string, method: Signature): GroupLayer => {
  const preset = structOf(api, String(method.api.preset));
  const added = text(method.api.method);

  if (!added) throw new Error(`api: ${group}.${method.name} (layer) needs the map's method adding it`);

  return {
    doc: method.doc,
    name: camel(method.name),
    type: String(method.api.layer),
    method: added,
    values: (preset.fields ?? []).map((f) => {
      const value = text(f.api.value);

      if (!value) throw new Error(`api: the preset ${preset.name}'s ${f.name} needs its \`value\``);

      return { name: camel(f.name), value };
    }),
  };
};

const layerGroups = (api: Api): LayerGroup[] =>
  api.items
    .filter((item) => item.kind === 'class' && item.api.layer_group)
    .map((declared) => {
      const options = structOf(api, String(declared.api.options));
      const [name = '', type = ''] = (text(declared.api.data) ?? '').split(':').map((part) => part.trim());
      const option = options.fields?.find((f) => f.name === 'data');
      const file = text(declared.api.file);

      if (!file) throw new Error(`api: ${declared.name} (layer_group) needs its file`);
      if (!type && !option)
        throw new Error(`api: ${declared.name} (layer_group) needs its data: a value (\`data\`) or its options'`);

      return {
        name: declared.name,
        doc: declared.doc,
        function: String(declared.api.layer_group),
        file,
        generics: text(declared.api.generics),
        data: type
          ? { name, type, positional: true }
          : { name: 'data', type: option ? fieldType(api, option) : '', positional: false },
        options,
        placement: declared.api.placement === true,
        prepare: text(declared.api.prepare),
        converters: text(declared.api.converters),
        host: (text(declared.api.host) ?? '').split(',').flatMap((member) => member.trim() || []),
        layers: methodsOf(declared, ['layer']).map((m) => groupLayer(api, declared.name, m)),
        types: typesOf(declared),
      };
    });

const layerQuery = (api: Api, layer: string, method: Signature): LayerQuery => {
  const convert = text(method.api.convert);
  const returns = text(method.api.returns);

  if (!returns) throw new Error(`api: ${layer}.${method.name} (query) needs what it returns`);

  return {
    doc: method.doc,
    name: camel(method.name),
    params: paramsOf(api, method),
    engine: String(method.api.query),
    convert,
    returns,
  };
};

const mapLayerAdd = (api: Api, layer: string, method: Signature): MapLayerAdd => {
  const convert = text(method.api.convert);

  if (!convert) throw new Error(`api: ${layer}.${method.name} (adds) needs the converter of its options`);

  return {
    doc: method.doc,
    method: camel(method.name),
    options: structOf(api, String(method.api.options)),
    convert,
    description: text(method.api.description),
  };
};

/** The value a setting's setter is given for undefined: its default when it is a literal, or the literal its option
 * falls back on (`options.playing ?? true`: `true`) */
const literalDefault = (setting: LayerSetting): string | undefined => {
  const fallback = new RegExp(`^options\\.${setting.name} \\?\\? (.+)$`).exec(setting.default ?? '');

  if (fallback?.[1]) return fallback[1];

  return setting.default === undefined || setting.default === 'undefined' || setting.default.includes('options.')
    ? undefined
    : setting.default;
};

/** The options a setting's setter sets: its own, or those it takes together (`fields`, a value more after its first) */
const ownKeys = (s: LayerSetting): OwnKey[] => {
  const { setter } = s;

  if (s.fields.length > 0) {
    const value = `{ ${s.fields.map((f) => `${f}: spec.${f}`).join(', ')} }`;

    return s.fields.map((key) => ({ key, setter, given: [value] }));
  }
  if (s.more.length > 0) {
    const keys = [s.name, ...s.more.map((m) => m.name)];

    return keys.map((key) => ({ key, setter, given: keys.map((k) => `spec.${k}`) }));
  }

  return [{ key: s.name, setter, default: literalDefault(s) }];
};

/** A setting's struct: its Rust type, or the one its TypeScript type names (`{ [K in keyof FlowStyle]?: … }`) */
const structNamed = (api: Api, rust: string, ts: string | undefined): string | undefined =>
  [rust.replace(/^Option<(.*)>$/, '$1'), ...(ts?.match(/\w+/g) ?? [])].find((name) =>
    api.items.some((item) => item.kind === 'struct' && item.name === name),
  );

/** A merged setting's value before any change: each field of its struct the option of its name, or the `default` of the
 * field */
const optionsOfStyle = (api: Api, param: Param): string | undefined => {
  const struct = structNamed(api, param.type, text(param.api?.ts));
  const values =
    struct &&
    (structOf(api, struct).fields ?? []).map((f) => {
      const [name, value] = [camel(f.name), text(f.api.default)];

      return `${name}: options.${name}${value ? ` ?? ${value}` : ''}`;
    });

  return values && `{ ${values.join(', ')} }`;
};

/** How a map's description gives a map layer (`description`): the fields of its merged setting's struct are its style
 * keys, its other settings named as one of its options are set by their setter */
const descriptionOf = (
  api: Api,
  declared: Declared,
  options: Declared,
  settings: (LayerSetting & { rust: string })[],
  entries: LayerEntries[],
): MapLayerDescription | undefined => {
  const type = text(declared.api.description);

  if (!type) return undefined;

  const style = settings.find((s) => s.merge);
  const styleStruct = style && structNamed(api, style.rust, style.type);
  const optionNames = new Set(optionFields(api, options).map((f) => camel(f.name)));

  return {
    type,
    styleKeys: styleStruct ? (structOf(api, styleStruct).fields ?? []).map((f) => camel(f.name)) : [],
    own: [
      ...entries.map((e) => ({ key: e.name, setter: e.setter, each: true })),
      ...settings
        .filter((s) => !s.merge && (optionNames.has(s.name) || s.name === 'values' || s.fields.length > 0))
        .flatMap(ownKeys),
    ],
  };
};

/** A map layer's options, those of the structs it flattens (`flatten`: a point cloud's style) in place of their field */
export const optionFields = (api: Api, options: Declared): Field[] =>
  (options.fields ?? []).flatMap((f) => (f.api.flatten ? optionFields(api, structOf(api, f.type)) : [f]));

const presetsOf = (api: Api, options: Declared): MapLayerPreset[] =>
  api.items
    .filter((item) => item.kind === 'struct' && item.api.preset && item.api.options === options.name)
    .map((preset) => {
      const fields = preset.fields ?? [];
      const params = fields.filter((f) => f.api.param === true);
      const isOption = (field: Field): boolean => optionFields(api, options).some((f) => f.name === field.name);
      const presetValue = (field: Field): MapLayerPreset['values'][number] => {
        const convert = text(field.api.convert);
        const value = convert ? `${convert}(${params.map((p) => camel(p.name)).join(', ')})` : text(field.api.value);
        const constant = text(field.api.constant);

        if (!value)
          throw new Error(`api: the preset ${preset.name}'s ${field.name} needs its \`value\` or \`convert\``);
        if (!isOption(field))
          throw new Error(`api: the preset ${preset.name}'s ${field.name} is not an option of ${options.name}`);

        return { name: camel(field.name), value, constant: constant ? { name: constant, doc: field.doc } : undefined };
      };

      return {
        doc: preset.doc,
        name: String(preset.api.preset),
        params: params.map((p) => ({ name: camel(p.name), type: text(p.api.ts) ?? tsType(api, p.type) })),
        values: [
          // A value it takes that is an option too is passed on as it is
          ...params.filter(isOption).map((p) => ({ name: camel(p.name), value: camel(p.name), constant: undefined })),
          ...fields.filter((f) => f.api.param !== true).map(presetValue),
        ],
        converters: fields.flatMap((f) => text(f.api.convert) ?? []),
      };
    });

const mapLayers = (api: Api): MapLayer[] =>
  api.items
    .filter((item) => item.kind === 'class' && item.api.map_layer)
    .map((declared) => {
      const options = structOf(api, String(declared.api.options));
      const add = call(api, declared, 'engine_add');

      if (declared.api.python === 'description' && !declared.api.description)
        throw new Error(`api: ${declared.name} is added by its description in Python but has none`);

      const prepare = text(declared.api.creation);
      const values = text(declared.api.values);
      const methods = methodsOf(declared, ['setting', 'entries', 'call', 'query', 'wait', 'adds']);
      const settings = methods
        .filter((m) => m.api.setting)
        .map((m) => ({
          ...layerSetting(api, declared.name, m),
          relink: m.api.relink === true,
          rust: m.params?.[0]?.type ?? '',
        }));
      const entries = methods.filter((m) => m.api.entries).map((m) => layerEntries(api, declared.name, options, m));
      const creation = add.params.flatMap((p): LayerCreation[] => {
        const option = options.fields?.find((f) => f.name === p.name && f.api.option);
        const setting = settings.find((s) => s.created.includes(p.name));

        // The values a setting gives together stand where the first of them does
        if (setting) return setting.created[0] === p.name ? [{ setting }] : [];

        if (!prepare && !values && !option)
          throw new Error(`api: ${declared.name}'s ${add.name} takes ${p.name}, not an option of its creation`);

        return [{ name: camel(p.name), convert: text(option?.api.convert) }];
      });
      const credits = text(declared.api.credits);
      // A creation of its own (`creation`, `values`) or a base read the options themselves
      const unread =
        prepare || values || declared.api.base ? [] : unreadOptions(api, options, { settings, entries, credits });

      if (unread.length > 0)
        throw new Error(
          `api: nothing reads ${options.name}'s ${unread.join(', ')}: an \`option\` or a setting's value`,
        );

      return {
        name: declared.name,
        doc: declared.doc,
        file: String(declared.api.file),
        converters: String(declared.api.converters),
        deps: declared.deps ?? [],
        options,
        method: String(declared.api.method),
        add,
        creation,
        prepare,
        releases: declared.api.release === true,
        base: text(declared.api.base),
        values,
        credits,
        types: typesOf(declared),
        settings,
        entries,
        calls: methods
          .filter((m) => m.api.call)
          .map((m) => ({
            doc: m.doc,
            name: camel(m.name),
            params: paramsOf(api, m),
            call: String(m.api.call),
          })),
        queries: methods.filter((m) => m.api.query).map((m) => layerQuery(api, declared.name, m)),
        waits: methods
          .filter((m) => m.api.wait && !m.api.setting)
          .map((m) => layerWait(declared.name, m, paramsOf(api, m))),
        adds: methods.filter((m) => m.api.adds).map((m) => mapLayerAdd(api, declared.name, m)),
        presets: presetsOf(api, options),
        description: descriptionOf(api, declared, options, settings, entries),
        component: text(declared.api.component),
        pythonDescribed: declared.api.python === 'description',
      };
    });

const sceneObjects = (api: Api): SceneObject[] =>
  api.items
    .filter((item) => item.kind === 'class' && item.api.scene_object)
    .map((declared) => {
      const options = structOf(api, String(declared.api.options));
      const add = call(api, declared, 'engine_add');

      methodsOf(declared, ['setting']);

      return {
        name: declared.name,
        doc: declared.doc,
        file: String(declared.api.file),
        converters: String(declared.api.converters),
        options,
        method: String(declared.api.method),
        add: add.name,
        remove: call(api, declared, 'engine_remove').name,
        creation: add.params.map((p) => {
          const option = options.fields?.find((f) => f.name === p.name);

          if (!option) throw new Error(`api: ${declared.name}'s ${add.name} takes ${p.name}, not one of its options`);

          return { name: camel(p.name), default: text(option.api.default) };
        }),
        settings: settingsOf(api, declared),
        component: text(declared.api.component),
      };
    });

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
        args: text(field.api.args),
        ts: text(field.api.ts),
        attribute: field.api.attribute !== false,
        convert: text(field.api.convert),
        default: text(field.api.default),
      };
    });

/** What a map method calls: the engine's call, the model's, a function of the SDK, else the map's own method (`send`) */
const callTarget = (engine: string | undefined, model: string | undefined, fn: string | undefined): MapMethod['on'] => {
  if (engine) return 'engine';
  if (model) return 'model';
  if (fn) return 'function';

  return 'map';
};

const mapMethod = (api: Api, block: string, method: Signature): MapMethod => {
  const engine = text(method.api.engine);
  const model = text(method.api.map);
  const fn = text(method.api.function);
  const send = text(method.api.send);

  // The call itself is checked by the typecheck of the generated method against the engine's or module's declarations
  if (!engine && !model && !fn && !send)
    throw new Error(
      `api: ${block}.${method.name} needs its engine call, its map call, its function or the map's method sending it`,
    );
  if (fn && !text(method.api.from))
    throw new Error(`api: ${block}.${method.name}: its function needs its module, from`);
  if (engine && text(method.api.args) && !(text(method.api.kept) && text(method.api.from)))
    throw new Error(`api: ${block}.${method.name}: \`args\` makes a kept value's call, by a function of \`from\``);
  if (text(method.api.kept) && (!engine || method.params?.length !== 1))
    throw new Error(`api: ${block}.${method.name}: a kept value is one value given to an engine call`);

  return {
    doc: method.doc,
    name: camel(method.name),
    params: (method.params ?? []).map((p) => ({
      name: camel(p.name),
      type: text(p.api?.ts) ?? tsType(api, p.type),
      py: text(p.api?.py),
      optional: p.api?.optional === true,
      rust: p.type,
      spread: p.api?.spread === true,
      default: text(p.api?.default),
    })),
    returns: text(method.api.returns),
    on: callTarget(engine, model, fn),
    call: engine ?? model ?? fn ?? send ?? '',
    from: text(method.api.from),
    args: text(method.api.args),
    option: text(method.api.option),
    convert: text(method.api.convert),
    python: method.api.python !== false,
    generics: text(method.api.generics),
    kept: text(method.api.kept),
    getter: method.api.getter === true,
    companion: text(method.api.companion),
    component: componentOf(api, block, method),
  };
};

const componentOf = (api: Api, block: string, method: Signature): MapMethod['component'] => {
  const name = text(method.api.component);
  const value = method.params?.[0];

  if (!name) return undefined;
  const declared = api.items.find((item) => item.name === value?.type);
  const object = declared?.kind === 'struct' ? declared.api.interface || declared.api.keywords : declared?.api.tag;

  if (!value || method.params?.length !== 1 || !object)
    throw new Error(`api: ${block}.${method.name}: a component sets one value, an object its props are the fields of`);

  return {
    name,
    value: tsType(api, value.type),
    changed: text(method.api.changed),
    collected: method.api.collected === true,
  };
};

/** How an attribute's text is read: as its option's number or position, else as text, unless it says `flag` */
export const attributeRead = (rust: string, said: unknown): ElementAttribute['read'] => {
  if (said === 'flag') return 'flag';
  if (isNumber(rust.replace(/^Option<(.*)>$/, '$1'))) return 'number';

  return rust.replace(/\s/g, '') === '[f64;2]' ? 'position' : 'text';
};

/** The attributes of `<isard-map>` its declarations mark (`attribute`): the camera's and the map options' fields, the
 * value of a map method taken again from an option (`setTerrain`, `option = "terrain"`) */
const attributes = (api: Api): ElementAttribute[] => [
  ...api.items
    .filter((item) => item.kind === 'struct')
    .flatMap((item) =>
      (item.fields ?? [])
        .filter((field) => field.api.attribute)
        .map((field) => ({
          name: kebab(camel(field.name)),
          option: camel(field.name),
          read: attributeRead(field.type, field.api.attribute),
          camera: item.name === 'Camera',
        })),
    ),
  ...api.items
    .filter((item) => item.kind === 'class' && item.api.map_methods)
    .flatMap((block) => block.methods ?? [])
    .flatMap((method) => {
      const value = method.params?.find((p) => p.api?.attribute);
      const option = text(method.api.option);

      if (!value) return [];
      if (!option) throw new Error(`api: ${method.name}'s attribute needs the option it is taken again from`);

      return [{ name: kebab(option), option, read: attributeRead(value.type, value.api?.attribute), camera: false }];
    }),
];

const mapMethods = (api: Api): MapMethod[] =>
  api.items
    .filter((item) => item.kind === 'class' && item.api.map_methods)
    .flatMap((b) => (b.methods ?? []).map((m) => mapMethod(api, b.name, m)));

const interfaces = (api: Api): Interface[] =>
  api.items.filter(
    (item): item is Interface => item.kind === 'struct' && (item.api.keywords === true || item.api.interface === true),
  );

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
        follows: declared.api.follows === true,
        pages: declared.api.pages === true,
        ...optionParams(asking.params ?? []),
        flat: flatOf(services, declared),
        returns,
      };
    });

export const modelOf = (api: Api): Model => {
  checkKeys(api);

  const services = moduleApi(api, 'services');

  return {
    api,
    featureLayers: featureLayers(api),
    featureLayerMethods: featureLayerMethods(api),
    layers: layers(api),
    layerGroups: layerGroups(api),
    mapLayers: mapLayers(api),
    sceneObjects: sceneObjects(api),
    settings: settings(api),
    mapMethods: mapMethods(api),
    attributes: attributes(api),
    interfaces: interfaces(api),
    moduleFunctions: moduleFunctions(services),
    services,
  };
};

/** A target's outputs from isard's model of the API */
export const outputsOf =
  (outputs: (model: Model) => Output[]) =>
  ({ api }: Context): Output[] =>
    outputs(modelOf(api));
