---
name: worker-boundary
description: How work goes from the page to isard's workers and back — typed protocol in a single file, transferred buffers, a tile always to the same worker, cancellation, nothing heavy on the main thread — and, natively, to threads. Use when adding a message or a job to a worker (basemap.worker.ts, decoder.worker.ts), when moving a computation between the page and a worker, when writing a layer that requests tiles, and when the user asks what runs in a Web Worker.
---

# The workers' boundary

## Who does what

| Side | Does | Does not |
|---|---|---|
| page (main thread) | decide what to request, send, receive, upload to the engine within the frame's budget (`UPLOAD_MS`) | fetch a tile, decode, evaluate the style per feature, cut, tessellate |
| worker | fetch, decoding, style per feature, cut, tessellation (wasm), Canvas 2D image | touch the engine or the DOM |
| pool (`map/workerpool.ts`, `decoding/task-pool.ts`, objects of the page) | create the workers, route, track the responses by `id`, cancel | compute |

Natively (`apps/native`), threads play the role of the workers. The computation functions are the same, those of the
pure crates: no second version is written for native.

## Rules

- **A single protocol file**: all messages typed in `decoding/tasks.ts` (the task worker, which runs the vector
  tiles' tasks too since slice 27.2b; `decoding/basemap/protocol.ts` is the `render` remainder's until slice 15.4: `start`, `cancel`, `forget`, `broadcast`, a result in 8-byte words), nothing
  sent outside these types (`satisfies BasemapRequest`, `TaskRequest`).
- **Transfer, do not copy**: each `ArrayBuffer` of a response goes into the transfer list (see `runVectors` in
  `cartography/worker/vectors.ts`).
- **One source tile, always the same worker** (`Task::affinity`, the source tile's key, given to `TaskPool.run`): the
  source tiles that worker keeps (`isard_layers::vector_tiles::source_tiles`) serve all the tiles cut from it.
- **Every request can be cancelled**: `AbortSignal` on the page side, `abort` message on the worker side, result
  ignored if it arrives after the cancellation.
- **A response states one of three cases**: a result, `missing` (nothing there), or `error`. Never a silent
  `undefined`.
- **The worker only keeps data**, never a layer's state: the style sent (`init`) is a copy, the layer's is
  authoritative (`readable-parameters`).

## Warning signs

- A `postMessage` without `satisfies` of the protocol type.
- A `TypedArray` in a response without its `.buffer` transferred.
- A `decode`, `evaluate` or `tessellate` imported in a page file.
- A loop over the features on the main thread (`perf-measure` sees it as long tasks).
- The same computation written in TS for the worker and in Rust for native (#536).
