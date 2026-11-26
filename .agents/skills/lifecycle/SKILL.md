---
name: lifecycle
description: How an isard object is born, reloads and dies the same way as the others — creation, destruction, GPU loss or engine recreated, cut or source change — through a single invalidation path instead of a special path per case. Use when writing a layer's create/dispose/remove/relink, when handling the loss of the GPU context, when adding a case where "everything must be requested again" (« tout doit être redemandé »), and when the user asks why recut, refresh or a separate reload exists.
---

# The lifecycle

## A single path

Loading the first time, reloading after GPU loss, and re-cutting after a style change are the same operation:
**the content in view is no longer valid, the usual path requests it again.**

```
invalidate (everything, or the nodes concerned)  →  the usual traversal sees empty nodes  →  it requests them again
```

- In the target, with the `SpatialTree` (decision of 25/11): `tree.invalidate_all()` or `tree.invalidate(nodes)`
  resets the nodes' state to "not loaded". There is no other reloading code.
- In main, the ad hoc equivalent is `recut` (`cartography/vectors.ts`): it forgets the parked tiles, cancels the
  requests and runs `update` again. It is called by three paths (engine recreated, draped, fill outline). It is the
  mechanism to replace, not to take over.

## The events, and what they do

| Event | Does | Does not |
|---|---|---|
| creation (`create(engine)`) | create the object on the engine side, send its parameters (its copy, `readable-parameters`), invalidate | keep a copy of the geometry on the TS side "for the recreation" (memory doubled) |
| engine recreated (GPU loss, `map.ts` `gpuLost`/`restore`) | the same `create`, nothing else | a special reloading path |
| parameter that changes the cut | invalidate | a call to a function set by the factory |
| parameter that only changes the style | restyle of the kept tiles | re-cut |
| removal (`remove`) | cancel the requests, free the engine, `free()` the wasm objects, remove the listeners | let a pending request write into a removed layer |

## Rules

- **Destruction undoes everything creation did**: each `on(...)` has its `off`, each request its `abort`, each wasm
  object its `free()`. It is written in the same place as the creation (`whenRemoved`, `stopWith`).
- **Nothing optional in the lifecycle**: no `this.recut?.()`. If the class needs to request again, it has its source
  in the constructor (`class-review`, check 3).

## Warning signs

- A second loading function next to `update`.
- A "dispose then queueMicrotask(recut)".
- A listener added without its removal in the same block.
