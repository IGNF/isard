---
name: report-an-error
description: How isard tells its failures apart and reports them (normal absence, cancellation, real error) in TypeScript, in the workers and in Rust — what to return, what to throw, where to say it once, what is never swallowed silently. Use when writing a catch, a .catch(() => undefined), a throw, a Result, a console.warn, when handling an HTTP response, and when an error is swallowed or shown several times (« erreur avalée », « signaler une erreur »).
---

# Report an error

## Three cases, three forms

| Case | TypeScript | Worker | Rust |
|---|---|---|---|
| **normal absence** (404 or 204 on a tile, nothing in the area) | `undefined` | reply `missing` | `None` |
| **cancellation** (view changed, layer removed) | `DOMException(…, 'AbortError')`, ignored without a message | request in `aborted`, result not posted | — |
| **real error** (network, malformed data, GPU) | `throw new Error('isard: …')`; HTTP: `httpError(url, status)` (`util/fetch.ts:6`) | reply `error` | `Result<T, Error>`; never `panic!` in a pure crate (a malformed MVT tile is an error: `crates/domain/layers/src/mvt.rs`) |

## Where to say it

- **Once, at the highest level**: a `console.warn('isard: …', error)` where the user can act. Example: the style that
  does not load is reported once by `ready` (`cartography/vectortiles.ts`), and the tiles and labels fail with it
  without repeating the message.
- **A `.catch(() => undefined)` is only allowed with a comment that says where the error is already reported**:
  `// Reported by the style's \`ready\``. Without that comment, it is a swallowed error.
- **At the wasm boundary**: a `Result` becomes a JS exception. On the TS side, catch it where a decision can be made
  (forget the tile and request it again later), not lower.
- **A message says what and where**: the URL, the tile (`z/x/y`), the layer. It starts with `isard:`.

## After an error

- A tile that fails is forgotten and requested again after a pause that doubles (`RETRY_FIRST_MS` to `RETRY_MAX_MS` in
  `crates/technique/graphic-engine/src/streaming/pace.rs`, from 1 s to 30 s), not
  in a loop.
- A wasm module that traps is made again with a fresh memory, the calls it was running failing (`recoverFromTrap` in
  `decoding/vector-tiles-module.ts`): report it once.

## Common mistakes

- Treating a 404 as an error: the screen fills with warnings for tiles that do not exist.
- Reporting a cancellation.
- `unwrap()` on data that came from the network.
