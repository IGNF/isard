---
name: add-a-setter
description: The steps to add or change a setter in isard (setStyle, setX, setPaintProperty, an option adjustable after creation) on a layer or on the map — where to declare it, which files to touch, in what order, what to check. Use when adding a method that changes a parameter of an existing object (« ajouter un setter »), or an option that should change without recreating the object.
---

# Add a setter

The why is in `readable-parameters`. Here, the steps.

## 1. Declared in Rust, or written by hand?

**A public setter is always declared in Rust and generated** (`generated-api`). Writing it by hand as in
section 3 is only for the web host layer (DOM).

- **A map setting, or a layer wasm-facade can generate** (feature layers, settings): declare it in
  its trade's module with its attributes, then `bun run api`. Example:
  `crates/domain/map/src/navigation/api.rs`, `CameraLimits`, field `max_pitch`:
  `#[api(default = "70", store = "maxPitch", engine = "setMaxPitch", getter)]`. A setting that outlives the engine
  (the time, the sun) is a map method of the map module's object (`map = "<jsName>"`, `option`: `map/api.rs`).
  The setter, the getter, the creation option and the bindings (React, `<isard-map>`, Python) are generated.
- **An option of a layer's style** (`setStyle`): a field of the style's struct, as below (section 2).
- **Otherwise**, by hand in the class, as in section 3. If wasm-facade's pattern is close, extending the pattern
  (`scripts/build/api/patterns.ts`) is better than a hand-written setter next to its generated neighbours.

## 2. An option of a layer's style

A style is one struct, declared and compiled (`crates/domain/layers/src/city/tiles3d/style.rs`, `lidar/style.rs`,
`networks/style.rs`, `FlowStyle` in `fields/layer.rs`). The page gives its object whole to one export, which reads it as
JSON (`js::json_of`, then the struct's `from_json`). Two hand-written files, three with a shader:

1. **The style's file**: the field with its doc; `#[cfg_attr(isard_api, api(default = "…"))]`, the TypeScript literal of
   its default, and the same value in `impl Default` (left out of both when undefined says something: a color); its
   number, with its bounds, where the style is made into what is drawn (`Tiles3dStyle::drawn`, `PointCloudStyle::points`).
2. **What uses it**: the field of the drawn style (`TileStyle` in `graphic-engine`'s `renderer/tiles3d.rs`) and the code
   reading it; then the shader.
3. `bun run api`, and a unit test of the value read and of the value refused, in the style's file.

The layer's `api.rs`, the export and the SDK do not name it: `merge` on `set_style` takes every field of the struct, and
`#[api(flatten)]` makes each an option of the creation. Never a positional argument added to the export. One
exception: the street wind takes `FlowStyle` with a height of 3 by default, its `default` written in `fields/api.rs`; an
option added to `FlowStyle` is named there too.

- A value refused is an `Err` naming the option (`style_json::read` for a type), before the layer's style is changed:
  the setter keeps the one before. A new style is read in `checkLayerStyle` too (`bindings/engine/src/engine.rs`, and
  `lostEngine` in `engine-loader.ts`, where each `add…` making a layer with this style answers 0: without an id,
  its setters send nothing): a wrong one is refused while the GPU is lost.
- JSON has neither infinity nor NaN (written `null`) nor functions (left out): read `null` on purpose where an infinite
  value has a meaning (`max_screen_space_error`); give a function by an export of its own (`setTiles3dFeatureColors`).
- One call may come at each frame (an animated opacity). Big arrays (a value per feature) stay typed arrays
  (`wasm-boundary`).

## 3. The hand-written setter, always in this order

```ts
setFacades(facades: boolean): void {
  this.map.engine.setFacades(this.id, facades);     // 1. the engine (one call, values already prepared)
  this.#facades = facades;                          // 2. the object's copy (its private field)
  this.map.requestRender();                         // 3. a frame
  this.emit('change', { facades });                 // 4. the event (add-an-event)
}
```

- The engine before the copy: a value it refuses throws and is not kept, so that a new engine (after a GPU loss) is
  never given it.
- A parameter that only changes the **style**: restyle what is kept, nothing is requested again.
- A parameter that changes the **cut** (the number of features in a tile): invalidate (`lifecycle`), with no separate
  path.
- A value the setter may refuse is refused by the engine call it makes, which throws (a `Result` in Rust, an exception
  in TypeScript: skill `report-an-error`); the generated setter has no separate checking step.
- No engine call before there is an `id`: before creation, the copy is enough, `attach(engine)` will send it.

## 4. The files to touch, for a hand-written setter

| What | Where |
|---|---|
| the setter and its field | the class |
| its getter | `add-a-getter` |
| the engine call, if it does not exist | `add-a-wasm-export` |
| a test: the setter then the getter returns the value; the engine received the call | `packages/typescript/test/<trade>/` (`write-a-unit-test`) |
| its doc and the CHANGELOG entry (`Added` or `Changed`) | `document-an-api` |

## Common mistakes

- The setter forgets the copy: the getter and a `create` after a GPU loss return the old value.
- The setter computes (evaluates an expression, walks features): that computation goes in a pure function, or in the
  worker.
- A setter without its getter.
