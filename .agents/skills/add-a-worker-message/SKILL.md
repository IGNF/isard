---
name: add-a-worker-message
description: The steps to add work to isard's workers — a new task in the one protocol (decoding/tasks.ts), its computation in the wasm module of its trade, its function in the trade's worker/ folder, its case in the task runner, its call through the pool or the engine's Tasks port, cancellation, the test. Use when a layer needs a worker to compute something new (« ajouter un message worker »), or when moving a computation from the main thread to a worker.
---

# Add a message to a worker

The rules are in `worker-boundary`. There is one worker (`workers/decoder.worker.ts`) and it takes no new message: a
new kind of work is a new task, by its name. The computation is written in Rust, in the crate of its trade; the worker is
the web implementation of the `Tasks` port of `isard-system`, threads its native one.

## The steps

1. **The computation**, in the pure crate of its trade: bytes in, 8-byte words out, a function the native threads call
   too (`isard_layers::vector_tiles::task::run`). Its wasm module exports it in one call (`add-a-wasm-export`), which
   takes the task's `AbortSignal` if it downloads. A module of its own: `bindings/README.md`, "Adding a module".
2. **The task's types**: a variant of `TaskAsked` and one of `TaskResult` in
   `packages/typescript/src/decoding/tasks.ts`. The doc says what the input contains and the unit of each number.
3. **Its function**, in the `worker/` folder of its trade (`cartography/worker/`, `city/worker/`, `lidar/worker/`,
   `weather/worker/`): `(asked, running) => Promise<Answer>`. It loads the module, calls it and returns
   `[result, transfers]`; every `ArrayBuffer` of the result goes in the transfers. A failure is thrown: the runner
   answers it as an error.
4. **Its case** in `run` of `packages/typescript/src/decoding/task-runner.ts`.
5. **Who starts it**:
   - the engine: `WebTasks::answered(host, name, arrived)` given to its layer's tasks in `setTasks`
     (`isard_system::web::tasks`), the name added to `ENGINE_TASKS` (`decoding/task-pool.ts`): the page answers the
     callback the task was started with, and the layer takes the result with `HostedTasks::take`;
   - the page: `pool.run(asked, signal, { affinity })` (`decoding/task-pool.ts`). The same `affinity` for the tasks
     that share a source tile or a file: they go to the worker that keeps it.
6. **What its tasks share** (a layer's style): broadcast once under the layer's key (`TaskPool.broadcast`), forgotten
   with it (`unshare`), not sent with each task.
7. **Cancellation**: `running.signal` is given to the module; after an `await`, a task cancelled stops there.
8. **The test**: through the protocol (`handleMessage` with a `start`, as
   `packages/typescript/test/workers/vector-tiles.test.ts`), and the computation's own in its crate.
9. **Measure**: new work on the data path is measured against main (`perf-measure`).

## Common mistakes

- The computation done on the page "because it is small": on thousands of features, it becomes a long task.
- An array returned without its `.buffer` in the transfers: it is copied.
- Layer state kept in the worker: the worker only keeps data (decoded tiles, copy of the style).
