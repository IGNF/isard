---
name: generated-api
description: What, in isard, is declared in Rust and generated (wasm-facade) — the TypeScript facade, React, the web component, Python, the reference — and what stays hand-written, so that no gesture writes by hand what should be generated. Use before adding or changing an option, a setter, a getter, an event, a class or a public method, when designing an SDK class, and when the user talks about generation (« génération »), facade (« façade »), wasm-facade or "maintaining only the Rust" (« ne maintenir que le Rust »).
---

# The API generated from Rust

The iTowns team wants to maintain only Rust. The goal: **all of `packages/` generated** from the Rust declarations
(tracked in issue #9 of IGNF/wasm-facade). Writing by hand what can be declared adds code to maintain in two
languages.

## What is declared (attributes `#[cfg_attr(isard_api, api(...))]`, read by wasm-facade)

| Notion | Rust declaration | Generated |
|---|---|---|
| a feature layer's class | `impl` block never compiled (`#[cfg(isard_api)] #[api(class, options = "…", style = "…", method = "…", …)]`) | the class, the map's `add…` method, React's component, Python's `add_…` |
| what a class's constructor takes first | `deps = "map: GeoMap"` on its `impl` block, the type's module in `wasm-facade.toml`'s `[imports]` | `constructor(map: GeoMap, options)`; never set afterwards |
| a layer's options, their defaults | struct with `api(options)`, its fields `api(default = "…")` | TS options, defaults, React, Python |
| setting changeable after creation | field with `engine = "<jsName>"`, `store`, `getter` | setter, getter (the copy kept in the generated facade, `settings.<store>`), attribute of `<isard-map>`, Python method |
| a map method that is one engine call (the camera's) | method of an `impl` block with `api(class, map_methods)`, `engine = "<jsName>"`, `returns = "…"`, values' `ts = "…"` | `GeoMap`'s method in `generated/map.ts`, Python's method |
| an object a map method takes or returns (`Camera`, `FlyToOptions`) | struct with `api(keywords)` (its fields Python's keywords too) or `api(interface)`; `flatten` extends, `required` makes an `Option` field required in TypeScript, `ts`/`py` override | the TS interface in `generated/types.ts` (the engine's d.ts exports it again), Python's keywords |
| a layer the map adds that is not a feature layer (the models) | `impl` block with `api(class, map_layer, method = "…", options = "…", deps = "…", file = "…", converters = "<trade>/….ts")` | its whole class in `file`, its options' interface, the map's `add…` method |
| the engine call adding it | `engine_add = "<jsName>"`, its parameters options marked `option` (with `convert = "<converter>"`, passed as the converter makes it: a point cloud's `crs` by `pageCrs`); or `creation = "<converter>"`, made once from the options (a model's `blob:` URL), its `release` called once the layer is removed | the kept `creation`, the `attach(engine)` that calls it |
| a map layer's options holding a style's fields (`addPointCloud({ colorBy })`) | a field `flatten` of the style's struct | `PointCloudOptions extends Partial<PointCloudStyle>, Placement`; its presets may name the style's fields |
| a map layer's style changed by part (`setStyle({ opacity })`) | method with `setting = "style"`, `merge`, its parameter the style's struct, each field's `default` in TypeScript on the field (`Tiles3dStyle`, `city/tiles3d/style.rs`) | the style kept, made of the options and the defaults, its setter taking some of it, its getter |
| a map layer's setting | method with `setting = "<field>"`, `convert = "<converter>"` (the converters' module sends it), `relink` to send it again once a new engine's layers are all there | the field, setter, getter, its sending in `attach` (and `relink`) |
| a map layer's dictionary changed entry by entry (`setUniform(name, value)`) | method `(name, value)` with `entries = "<option>"`, `convert = "<sender>"`, `declared` when only the names of its creation are taken | the entries kept by name, setter, getter, their sending in `create`, their keys in a map's description |
| a setting the creation call takes itself (a layer's anchor, a box) | `created = "<the call's parameters>"` beside `setting`, `args = "<fn>"` making the engine's values; a second value (`altitude`) with its `default`; `fields = "vertices, instances"` for a value made of several options | passed by the creation, sent by its setter only |
| a change of a map layer nothing keeps (a texture's region) | method with `call = "<converter>"` | the method: the converter called with the engine, the id and its values |
| what the map draws that is not a layer (an effect) | `impl` block with `api(class, scene_object, method = "…", options = "…", engine_add = "…", engine_remove = "…", file = "…", converters = "…", component = "…")`, its settings as a layer's | its class (given again to a new engine), the map's `add…` method, its component |
| a map value several components give together (`<Viewshed>`) | `component = "<Name>", collected` on the map method | the component: every mounted one's value given in one list |
| a question to the engine about a map layer | method with `query = "<jsName>"`, `convert = "<converter>"` reading the answer, `returns = "…"` | the method, undefined while the layer has no id |
| a map layer's React component (`<StreetWind>`) | `component = "<Name>"` on its `map_layer` block (it needs its `description` type) | `<Name>` = `<Layer type="…">`, `<Name>Props`, in `generated/react/components.tsx`; each description type's handle in `LayerHandles` |
| a map value set while a component is mounted (`<ClipVolume>`, `<FirstPerson>`) | `component = "<Name>"` on a map method taking one object (an `interface`/`keywords` struct or a tagged enum); `changed = "<event>"` for the map's own change told back | `<Name>` (props: the object's fields, compared by value; undefined once unmounted; `onChange` from the event), `<Name>Props` |
| an attribute of `<isard-map>` | `attribute` on a field of `Camera` (moves the camera) or of `GeoMapOptions`, or on a map method's value taken again from its `option` (`setTerrain`); read as a number or a position `lon,lat` from its Rust type, `attribute = "flag"` for present/`true`/`false`/a name | `ATTRIBUTES` in `generated/element.ts` (`observedAttributes`, reading, camera or option) |
| event | enum with `api(events, host = "…")`, one variant per event | `interface …Events`, `on(type, listener)` that returns the stop, protected `emit` |
| callback | `js_sys::Function` parameter with `callback = "(…) => …"` | the typed parameter |
| a function an option takes (a point cloud's files over a box, a CRS's inverse) | a free `fn` never compiled with `api(callback = "<its type>")`, `async` for a promise; the option's type that name. A list of numbers is a typed array (`&[f64]` → `Float64Array`): the page called once per batch, never per point | `type PointCloudFiles = (bbox: …, signal: AbortSignal) => Promise<PointCloudFile[]>` in `generated/types.ts` (or its `file`), imported where named; `option` passes it to the engine call as a `js_sys::Function` |
| an option of one type or another (`edl: boolean \| { strength, radius }`) | an enum with `api(union)`, each variant carrying one value (`Enabled(bool)`, `Tuned(EdlStyle)`, the record an `api(interface)` struct) | `type Edl = boolean \| EdlStyle`; Python `bool \| dict[str, Any]` |
| an option by integer keys (a class code) | `BTreeMap<u8, ClassStyle>` | `Record<number, ClassStyle>`; Python `dict[int, …]` (JSON's keys are texts: the reader takes them back as numbers) |
| a map layer's options ready-made (`batiments3d()`, `vpcFiles(url)`) | struct with `api(preset = "<function>", options = "<its options>")`, its fields `value = "<TypeScript literal>"` (`constant = "<NAME>"` exported too), `param` for a value the function takes (passed on where an option has its name), `convert = "<converter>"` for what the layer's converter makes of those values | `vpcFiles(url, options = {})`, the options given over its values, the converter imported |
| feature layers an entry point adds together from one piece of data (`addTacticalGraphics`, `addMilitarySymbols`) | `impl` block with `api(class, layer_group = "<function>", options = "…", file = "…")`, a method `layer = "<class>", method = "<the map's>", preset = "…"` per layer; its options a struct `api(group_options)`, each layer's ready-made options a struct `api(layer_preset)` with `value` fields; `prepare` + `converters` for what the page prepares from each data | the options' interface, the group's interface (its layers, `setData`, `remove`), the function |
| a type named as another (`Point`, a pair the page gives as an array) | struct with `api(alias = "[x: number, y: number]")` | `type Point = [x: number, y: number]` in `generated/types.ts` |
| a union of names and types (`'globe' \| ConicProjection`, a template of texts) | enum with `api(union)`: a variant without a value its name, one with a value its type, `ts` on a variant for what Rust has no type of (`` `EPSG:326${number}` ``) | `type Projection = …` |
| what a package entry other than `isard` exports (`isard/projections`, `isard/formats`, `isard/geoplateforme`) | `entry = "projections"` on the function, record, class or preset | the names the entry exports (`generated/projections.ts`), which `projections.ts`, by hand, exports with its own |
| what the SDK calls for itself | `internal` on the function or the record | `@internal`: out of the entry, the declarations and the reference |
| call to the engine | `js_name` method of a `#[wasm_bindgen] impl Engine` block | for the calls a class adds, replaces and removes itself by (`engine_add`, `engine_set`, `engine_remove`) and a field sets (`engine`), its signature in `scripts/build/api.json`; one named by a method (`engine`, `query`, `wait`) is checked by the typecheck alone, by the types of its arguments: **two numbers in the wrong order pass**, so reread the order |

Reference of the attributes' keys, one line each: `scripts/build/api/keys.ts` (a key it does not list, or a value of the
wrong kind, stops the generation; a new key is added there); how they go together: the header of `patterns.ts`. A new
embedded module, entry of the package or class whose instances only the map makes is added to the tables of the targets
(`MODULES` in `targets/embedded.ts`, `ENTRIES` and `HANDLES` in `targets/index.ts`). isard's configuration: `wasm-facade.toml`, plugins in `scripts/build/api/targets/`. The generated
files are not in git; `scripts/build/api.json`, the contract, is. All the TypeScript ones are in
`packages/typescript/src/generated/`, under the trades' folder names, with the modules' bindings in `generated/wasm/`:
nothing there is written by hand, and nothing generated is elsewhere (`scripts/lint/generated-folder.ts`). In a
declaration, `file` is a path under `generated/`; `types`, `converters` and `from` are paths under `src/`, a generated
module named with its `generated/`. Python's one file is `packages/python/src/isard_map/_map_api.py`.

The package's entries (`packages/typescript/src/index.ts`, `projections.ts`…, `react/index.ts`) are short files written
by hand: their documentation, `export * from './generated/index.ts'` (their own generated list), then the names of the
code written by hand. The generated lists come from `targets/index.ts`: every declaration a generated file exports is
public unless its documentation starts with `@internal`; for the other entries, the declarations that name them
(`entry = "…"`) and the files they take whole (`ENTRIES`: `defense/` is `isard/military`); for `isard/react`, the
components (the React target). By hand there: the root `<IsardMap>`, its context and hooks, and the components of what
is not declared yet (vector tiles, custom layers, swipe, photos, panoramas). Two `export *` giving the same name drop it
without an error: an entry has a single one. The public surface is frozen in
`tests/fixtures/public-surface.json` (`bun scripts/test/public-surface.ts` records a change made on purpose;
`bun test scripts/test` fails on any other).

## What stays hand-written

Only what has no equivalent in Rust: the web host layer.
- the DOM: markers, popups, controls, gestures and pointer events;
- the workers' host (the pool, `postMessage`): the web implementation of the `Tasks` port;
- the loading of the wasm modules (`engine-loader.ts`).

This layer stays thin and stable. A domain rule or a computation never goes there.

## The steps, for every public gesture

1. Declare it in Rust, in the module of its trade (`place-the-code`).
2. If a wasm-facade pattern is missing (the getter of a layer's style, for example), **extend the pattern**:
   `scripts/build/api/patterns.ts` and the target (`scripts/build/api/targets/typescript.ts`, `layerClass()`) for
   isard, or wasm-facade itself if it is a generic case. A hand-written base class that generated classes extend
   (`FeatureLayerBase` in `packages/typescript/src/data/features.ts`) counts as generated territory: a new public member
   goes to the generator, not to that base. If its neighbour (`setStyle`) is still hand-written there, move the pair
   to the generator, or stop and say so in the report; never add the member by hand next to it.
3. `bun run api` (or `bun run build`), then `bun run lint`, which runs `wasm-facade check`.
4. Reread the generated TS as a user would read it: names, docs, types.

## Warning signs

- A public SDK class written entirely by hand, while its options and its settings exist in Rust.
- Docs written in TS for a member declared in Rust.
- A file of `packages/typescript/src/generated/` modified by hand (it will be overwritten at the next build).
- A public member added to a hand-written base class of generated classes (`FeatureLayerBase`).
- A getter named other than `getX()`: getters are methods everywhere, as wasm-facade generates them (`getMaxPitch`;
  `accessors = "methods"` in `wasm-facade.toml`) and as MapLibre names them (`getStyle`, `getPaintProperty`); no
  read-only property.
- A dependency set after construction (`layer.map = …`, an `attach(map)`), or the engine kept in a layer's field: the
  map replaces its engine (the placeholder until `GeoMap.create` adopts the real one, a new one after a GPU loss), so
  a layer reads it from the map (`this.map.engine`) or gets it as a parameter (`attach(engine)`).
