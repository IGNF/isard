---
name: write-a-unit-test
description: Where and how to write a unit test in isard, in Rust and in TypeScript — location enforced by the lint, a name that states the behaviour, what to test (the pure function, not the wiring), real values, commands to run it alone. Use when adding or fixing a function, a setter, a worker job, an export (« écrire un test unitaire »), and before saying a change is tested.
---

# Write a unit test

## Where

| Language | Location | Run alone |
|---|---|---|
| Rust | at the end of the tested module: `#[cfg(test)] mod tests { use super::*; … }`. Never a `tests.rs` under `src/` (the lint rejects it, `bun scripts/lint/inline-tests.ts` puts it back in place) | `cargo test -p <crate> <name>` |
| Rust, integration | the crate's `tests/` folder (`crates/domain/geodesy/tests/proj.rs`) | `cargo test -p <crate> --test <file>` |
| TypeScript | `packages/typescript/test/<trade>/<file>.test.ts`, at the same path as the source | `bun test packages/typescript/test/<trade>/<file>.test.ts` |

## How

1. **The name states the behaviour**, like a sentence: `fn tiles_nest_in_their_ancestors()`,
   `fn a_filter_is_evaluated_at_each_whole_zoom_a_tile_is_drawn_over()` (`crates/domain/layers/src/vector_tiles/styles.rs`).
2. **One behaviour per test**, and the edge case next to the normal case: antimeridian, empty tile, level 0, overzoom,
   `NaN`.
3. **Test the pure function, not the wiring.** Extract the rule (tile choice, cut, style evaluation) into a function
   and test it directly. If a test needs to simulate the engine, the map and a worker to check a rule, the rule is in
   the wrong place (`class-review`).
4. **Real values**: a real tile (fixture in the trade's test folder), real coordinates, with the expected value
   computed by hand or by a reference, not copied from the code's output.
5. **For a setter**: set, then get returns the value; the engine received a single call; the event fired.
6. **It fails first**: watch it fail without the change (or with the bug), then pass.

## Common mistakes

- A test that copies the implementation (same computation in the test and in the code).
- A test that depends on the network or on the time: fixture and injected clock.
- A performance test disguised as a unit test: performance is measured with `perf-measure`, not with an `expect` on a
  duration.
