---
name: class-review
description: isard's consistency grid at the class and module level (TypeScript and Rust) — who owns the state, where the dependencies come from, what the class exposes, how it crosses a boundary (wasm, worker), how it is born and dies. Use before writing or porting a class, a struct or a module in the new codebase, after changing one, in the pre-merge review (before-merge), and when the user says a class mixes things (« mélange »), that an object is built "half elsewhere" (« à moitié ailleurs ») or that its parameters cannot be seen.
---

# Review of a class

`place-the-code` says **where** a notion goes (crate, module). This skill says **how** the class that carries it is
made, so that all isard classes have the same shape. It applies to a TS class, a Rust struct with its `impl`, or a
module that holds state.

## Procedure

1. **Write the class's card** before judging (one line each, with `file:line`):
   - its notion (one sentence; if it needs "and", it is two classes);
   - its state: each field, and who writes it;
   - its dependencies: what it receives, from whom, when;
   - what it exposes: public methods, getters, events;
   - its boundaries: calls to the wasm engine, messages to the workers;
   - its lifecycle: creation, destruction, GPU loss, source change.
2. **Run the grid** line by line.
3. **Go back over what is taken from the existing code**: each element "kept as is" goes through the grid again.
   Keeping a mechanism that a rule of the grid forbids is the most frequent gap.

## The grid

| # | Check | Typical gap (real examples from main) | Detailed skill |
|---|---|---|---|
| 1 | **One notion per class** | `VectorTiles` loads the style, drives the workers, creates rasters, and builds trees, street lamps, wind (`cartography/vectortiles.ts`) | `place-the-code` |
| 2 | **The state lives in the class that describes it** | a `VectorLayer`'s modified style kept in a closure of the factory (`state.own`, `cartography/vectortiles/companions.ts`) | `readable-parameters` |
| 3 | **Dependencies arrive in the constructor, typed, required** | `restyle`, `recut`, `refresh`, `styled`: optional `@internal` fields set afterwards, called through `?.()` which does nothing if they are missing (`cartography/vectors.ts`) | — |
| 4 | **Dependencies in one direction** | a source that receives the layer (`follow(layer)`) while the layer receives the source: each knows the other. The source gives values or events, the layer consumes them | — |
| 5 | **What is settable is readable** | `setStyle` without `getStyle()` (`data/features.ts`), `setPaintProperty` without `getPaintProperty` | `readable-parameters` |
| 6 | **One boundary, one shape** | 18 positional arguments to the engine; a JS object built by hand without a checked type; a heavy computation on the main thread | `wasm-boundary`, `worker-boundary` |
| 7 | **A single (re)loading path** | GPU loss, cut change and first load through three paths (`recut`, `refresh`, `update`) | `lifecycle` |
| 8 | **No domain rule in the display class** | `isStreet`, `dashes`, `lineCap` evaluated in the layer; they are pure functions of the style | `place-the-code` |
| 9 | **The name says the content** | `context`, `state`, `utils`, `Renderer` (a style key on the worker side, not a renderer) | `architecture-review` |
| 9 bis | **Generated rather than written** | a public SDK class written by hand while its options, its settings and its events can be declared in Rust | `generated-api` |
| 10 | **Same shape as its siblings** | two tile layers that follow the view through two mechanisms (the streaming's traversal and `tilesAround`) | — |

Check 3 has no "internal" exception: an `@internal` set from outside is a hidden dependency like any other.

## Report

First the verdict, in one sentence: the class is consistent, or not, and why. Then the card, then a table
`check → gap (file:line) → fix`. A fix that changes the split (a class in two, a notion moved) goes through
`architecture-review` again. A fix the grid does not decide becomes a decision to put (`architecture-decision`).

## Warning signs

- "We keep X as is" without having run X through the grid.
- A `?.()` on a field of the class itself.
- A public method that modifies, without a getter that reads back.
- A factory (`vectors(context, …)`) longer than the class it builds.
- A comment that explains a contract ("set by its `VectorTiles`"): the contract must be a type.
- A budget, a cache or a queue kept in the TS class while the native app (`apps/native`) needs it too (the upload
  queue under `UPLOAD_MS`, the parked tiles): it belongs to the engine, for both.
- An `emit` ("each setter emits `change`") without a public `on` method or an events type in the signature.
- An interface that cites a member its type does not declare ("`followView` comes from the source" without
  `followView` in the source's type).
