---
name: add-a-worker-message
description: The steps to add work to isard's workers (a new message or job type in basemap.worker.ts, decoder.worker.ts) — the type in the protocol, the job, the reply and its transfers, the call through the pool on the page side, cancellation, the test. Use when a layer needs a worker to compute something new (« ajouter un message worker »), or when moving a computation from the main thread to a worker.
---

# Add a message to a worker

The rules are in `worker-boundary`. Here, the steps, for the basemap worker (`basemap`). The task worker
(`workers/decoder.worker.ts`) takes no new message: a new kind of work is a task's name in `decoding/tasks.ts`
(`TaskAsked`, `TaskResult`), its function in the `worker/` folder of its trade, a case in `decoding/task-runner.ts`,
and on the Rust side a `WebTasks::new(host, name)` given to its layer (`isard_system::web::tasks`).

## The steps

The steps below are those of `main`. In the target (workshop of 26/11), work goes through the `Tasks` port of
`isard-system`: a work type and bytes in, bytes out, with the computation in Rust in the module of its trade. The SDK's
workers are only its web implementation, threads its native implementation: no computation job is written in
TypeScript any more.

1. **The request type**: a variant of `BasemapWork`, and the reply type: a variant of `BasemapReply`, in
   `packages/typescript/src/decoding/basemap/protocol.ts`. The doc says what the request contains and the unit of each
   number.
2. **The computation**, in the `worker/` folder of its trade: `cartography/worker/`, `city/worker/`.
   It is a function `(r: Renderer, work: WorkOf<'myType'>) => Promise<…>`. If the computation exists in Rust in a pure
   crate, call it through its wasm module instead of rewriting it in TS (#536).
3. **The job**: an entry in the `jobs` table of `packages/typescript/src/workers/basemap.worker.ts`. It returns
   `[reply, transfers]`, or `undefined` for "nothing there" (reply `missing`). Every `ArrayBuffer` of the reply goes
   in the transfers.
4. **Cancellation**: before long work or after an `await`, the job checks `aborted.has(work.id)` and returns
   `undefined`. The result of a cancelled request is not posted as a result.
5. **Page side**: `pool.request(pool.worker(vz, vx, vy), work, owner, signal)` (`map/workerpool.ts:187`). Keep the same
   worker for the same source tile, with an `AbortSignal` and an owner (the layer), so that its destruction cancels its
   requests.
6. **The test**: `packages/typescript/test/workers/basemap.worker.test.ts` for the message, and the computation's test
   in `test/<trade>/` (pure function, without a worker).
7. **Measure**: new work on the data path is measured against main (`perf-measure`).

## Common mistakes

- The computation done on the page "because it is small": on thousands of features, it becomes a long task.
- An array returned without its `.buffer` in the transfers: it is copied.
- Layer state kept in the worker: the worker only keeps data (decoded tiles, copy of the style).
