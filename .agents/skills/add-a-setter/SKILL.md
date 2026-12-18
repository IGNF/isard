---
name: add-a-setter
description: The steps to add or change a setter in isard (setStyle, setX, setPaintProperty, an option adjustable after creation) on a layer or on the map — where to declare it, which files to touch, in what order, what to check. Use when adding a method that changes a parameter of an existing object (« ajouter un setter »), or an option that should change without recreating the object.
---

# Add a setter

The why is in `readable-parameters`. Here, the steps.

## 1. Declared in Rust, or written by hand?

**In the target, a public setter is always declared in Rust and generated** (`generated-api`). Writing it by hand as in
section 2 is only for `main` code not yet ported, and for the web host layer (DOM).

- **A map setting, or a layer wasm-facade can generate** (feature layers, settings): declare it in
  its trade's module with its attributes, then `bun run api`. Example:
  `crates/domain/map/src/navigation/api.rs`, `CameraLimits`, field `max_pitch`:
  `#[api(default = "70", store = "maxPitch", engine = "setMaxPitch", getter)]`. A setting that outlives the engine
  (the time, the sun) is a map method of the map module's object (`map = "<jsName>"`, `option`: `map/api.rs`).
  The setter, the getter, the creation option and the bindings (React, `<isard-map>`, Python) are generated.
- **Otherwise**, by hand in the class, as below. If wasm-facade's pattern is close, extending the pattern
  (`scripts/build/api/patterns.ts`) is better than a hand-written setter next to its generated neighbours.

## 2. The hand-written setter, always in this order

```ts
setFacades(facades: boolean): void {
  this.#facades = facades;                          // 1. the object's copy (its private field)
  this.map.engine.setFacades(this.id, facades);     // 2. the engine (one call, values already prepared)
  this.map.requestRender();                         // 3. a frame
  this.emit('change', { facades });                 // 4. the event (add-an-event)
}
```

- A parameter that only changes the **style**: restyle what is kept, nothing is requested again.
- A parameter that changes the **cut** (the number of features in a tile): invalidate (`lifecycle`), with no separate
  path.
- A value the setter may refuse is checked **before** step 1 (declared `check = "<method>"` next to `setting`): it throws
  with the layer as it was, nothing kept or sent (`setMask`, `checkMask`).
- No engine call before there is an `id`: before creation, the copy is enough, `create(engine)` will send it.

## 3. The files to touch

| What | Where |
|---|---|
| the setter and its field | the class |
| its getter | `add-a-getter` |
| the engine call, if it does not exist | `add-a-wasm-export` |
| a test: the setter then the getter returns the value; the engine received the call | `packages/typescript/test/<trade>/` (`write-a-unit-test`) |
| its doc and the CHANGELOG entry (`Added` or `Changed`) | `document-an-api` |
| React Native, if the public API changes | rebuild `packages/react-native`, then a full `bun run test` before pushing |

## Common mistakes

- The setter forgets the copy: the getter and a `create` after a GPU loss return the old value.
- The setter computes (evaluates an expression, walks features): that computation goes in a pure function, or in the
  worker.
- A setter without its getter.
