---
name: add-a-getter
description: The steps to expose a parameter of an isard object for reading (a layer's style, a map setting, a MapLibre style property) — where to read from, what to return, how to name it, when it is generated. Use when adding a getter (« ajouter un getter »), when completing a setter that has no counterpart, and when the user wants to see an object's parameters without recreating it.
---

# Add a getter

The why is in `readable-parameters`.

## The steps

The getter of a public member is generated (`getter` on the Rust declaration, `generated-api`). The hand-written steps
below apply only to the web host layer (the DOM: markers, popups, controls; the worker pool; the loading of the wasm
modules) and to classes that have no Rust declaration at all. A layer whose options are declared in Rust (lines,
circles, fills) gets its getter from the generator (`generated-api`, step 2), even while part of it, such as its
hand-written base class `FeatureLayer`, is not generated yet. The steps also say what the generated getter must do.

1. **Read the object's copy**, never the engine. If the value is kept nowhere in the object (a closure of the factory,
   `state.own` in `cartography/vectortiles/companions.ts`), first move it into a private field of the class.
2. **Return a frozen copy** if the value is an object or an array:
   ```ts
   getStyle(): Readonly<FillStyle> {
     return Object.freeze({ ...this.#style });
   }
   ```
   A number, a string or a boolean is returned as is.
3. **Name it after its setter, as a `getX()` method**, never a read-only property: `getStyle()` for `setStyle`
   (as `PointCloudLayer` has it), `getMaxPitch()` for `setMaxPitch` (wasm-facade generates the pair), MapLibre's
   pairs when imitating MapLibre (`getPaintProperty(layer, name)` for `setPaintProperty`).
4. **If it is declared in Rust**, add `getter` to the field's `api(...)` attribute in the `api` module of its trade (`crates/domain/layers/src/feature_layers/api.rs`),
   then `bun run api`. It is not written by hand.
5. **Test it**: set, then get returns the given value; changing the returned object throws (frozen) and changes
   nothing.

## Common mistakes

- Returning `this.#style` itself: the caller changes it and the engine does not know.
- Returning the evaluated value (`VectorLayer.layers`, sublayers converted for the engine) instead of the one the user
  gave. Both can exist, under two different names.
- A getter that calls `this.map.engine.…`.
