---
name: readable-parameters
description: How a configurable isard object (layer, map, style, source) keeps its parameters, exposes them for reading and signals that they change, without recreating the instance or reading back from the engine. Use when writing or reviewing a setter (setStyle, setPaintProperty, setX), when adding an option to a layer or to the map, when declaring an API in the api module of its trade (wasm-facade), and when the user asks how to see or follow an object's settings (« réglages », « paramètres »).
---

# Readable parameters

## The four elements, for each configurable object

1. **A single copy, in the object itself**: a private field, not a closure of the factory, not a global `Map`, not
   the engine.
2. **A getter that returns a frozen copy** (steps: `add-a-getter`). If the internal object were returned, a
   `layer.style.color = …` would change it without telling the engine, and the display would not follow.
3. **A setter that always does the same thing, in the same order**: the call to the engine (it throws on
   a value it refuses, then not kept), the copy, `requestRender()`, the event (steps: `add-a-setter`).
4. **A change event**, emitted by each setter, that an interface or a binding (React, `<isard-map>`) follows (steps:
   `add-an-event`). Emitting assumes a public method `on(type, listener): () => off` in the class's signature, with
   the type of its events: an emitted event that nobody can listen to does not exist.

For an API that imitates MapLibre, keep its names in pairs: `setPaintProperty` and `getPaintProperty`,
`setLayoutProperty` and `getLayoutProperty`, `setStyle` and `getStyle`.

## Never read back from the engine

The engine only keeps evaluated values: floats per feature, converted sublayers. Reading a parameter by calling the
engine would make a second source of truth, a wasm round trip, and would return a value that is not the one the user
gave. The getter reads the object's copy.

## Generated when declared in Rust

An option declared in the `api` module of its trade (`crates/domain/layers/src/feature_layers/api.rs`) (`#[cfg_attr(isard_api, api(...))]`) has its getter **generated**:
- `getter` on the field for a map setting (patterns in `scripts/build/api/patterns.ts`);
- for a pattern that cannot write the getter or the event yet, extend the pattern rather than writing the getter by
  hand next to it: otherwise one layer would have a hand-written getter while its neighbour has a generated one.

## Warning signs

- A `protected style` or `private options` without a public getter.
- A `setX` method without its `getX()` method (a getter is a method, never a read-only property).
- An object's state in a closure of the factory (`state.own`, `cartography/vectortiles/companions.ts`).
- A getter that calls `this.map.engine.…`.
- A getter that returns `this.#style` itself.
