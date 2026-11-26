---
name: add-a-getter
description: The steps to expose a parameter of an isard object for reading (a layer's style, a map setting, a MapLibre style property) — where to read from, what to return, how to name it, when it is generated. Use when adding a getter or a read-only property (« ajouter un getter »), when completing a setter that has no counterpart, and when the user wants to see an object's parameters without recreating it.
---

# Add a getter

The why is in `readable-parameters`.

## The steps

In the target, the getter of a public member is generated (`getter` on the Rust declaration, `generated-api`); the steps
below apply to what is written by hand (`main` code not yet ported, web host layer), and say what the generated getter
must do.

1. **Read the object's copy**, never the engine. If the value is kept nowhere in the object (a closure of the factory,
   `state.own` in `cartography/vectortiles/vectors.ts`), first move it into a private field of the class.
2. **Return a frozen copy** if the value is an object or an array:
   ```ts
   get style(): Readonly<FillStyle> {
     return Object.freeze({ ...this.#style });
   }
   ```
   A number, a string or a boolean is returned as is.
3. **Name it after its setter**:
   - a `style` property for `setStyle`;
   - `getX()` when the setter is `setX(value)` and wasm-facade generates the pair (`getMaxPitch`);
   - MapLibre's pairs when imitating MapLibre (`getPaintProperty(layer, name)` for `setPaintProperty`).
4. **If it is declared in Rust**, add `getter` to the field's `api(...)` attribute in `legacy/crates/engine/src/public/`,
   then `bun run api`. It is not written by hand.
5. **Test it**: set, then get returns the given value; changing the returned object throws (frozen) and changes
   nothing.

## Common mistakes

- Returning `this.#style` itself: the caller changes it and the engine does not know.
- Returning the evaluated value (`VectorLayer.layers`, sublayers converted for the engine) instead of the one the user
  gave. Both can exist, under two different names.
- A getter that calls `this.map.engine.…`.
